// WebAssembly Text (WAT) code generator for Encantis
// Generates S-expression format WAT from AST + TypeCheckResult

import type * as AST from './ast'
import { argValue, partBinding, ungroupedType } from './ast'
import { blockTerminates, isAddress, settled, typeKey, isExactShift, isNoneLiteral, isRefusedType, isGenericDecl, INSTANCE_STRIDE, addressedLiteral, testIds, testsToRun, modulesWithoutTests, modulesOfTestBuild, namedPartAt, setPatternNames, isCallableName, type CapturedVar, type InstanceInfo, type StoredValue, type NestedCall, type TypeCheckResult, type ProgramCheckResult, type Symbol as CheckSymbol } from './checker'
import { elementAt, rangeCount, rangeOf, rangeSlice, strideOf, viewCount, type Words } from './ranges'
import { aliasesOf, isSourceImport, resolveModulePath } from './loader'
import type { LoadedModule } from './loader'
import {
  type ResolvedType,
  type ResolvedField,
  isSigned,
  isFloat,
  isInteger,
  unwrap,
  primitiveByteSize,
  byteSize,
  wasmTypes,
  flattenType,
  flatSuffixes,
} from './types'
import * as RT from './types'
import { DataLimitError, dataToWat, buildMemoryData, laidOutElements, type LiteralSource, literalLength, type DataRef, type DataSectionBuilder } from './data-pack'
import { literalByte, MOST_MOVED } from './literal-byte'
import { wideCall, wideHelperName, wideHelpersFor, type WideBinaryOp } from './wide-int'
import { f32Of, nanBitsAt } from './utils'
import { type Marks, putMark } from './marks'

// === Context ===

export interface CodegenContext {
  // The statements after the one being written in its list: all that see
  // the variable it declares
  after?: () => AST.Statement[]
  // The range that a slice variable read only by loops is, by the registers
  // it has, each part a constant or in a local of its own (setToRange); and
  // whether a loop has yet to test that it fits
  ranges?: WeakMap<string[], { range: RangeParts; tested: boolean }>
  // In a branch written again, where an `if let` holds its range (ifLetArm)
  holds?: boolean
  // Types of bindings and declarations from the checker ("offset:kind" keys)
  types: Map<string, ResolvedType>
  // Types of expressions from the checker, by AST node
  exprTypes: Map<AST.Expr, ResolvedType>
  // Implicit widenings from the checker: expression → the wider type its
  // value is used as
  coercions: Map<AST.Expr, ResolvedType>
  // Folded expressions and the scalar parts of constant initializers
  constants: Map<AST.Expr, StoredValue>
  // Symbol table from checker
  symbols: Map<string, CheckSymbol>
  // Local variable names → WASM local names (handles flattening)
  locals: Map<string, string[]>
  // Parameters (flattened)
  params: Map<string, string[]>
  // Literal refs from data section (AST offset → DataRef)
  literalRefs: Map<number, { ptr: number; len: number }>
  // Indentation level for formatting
  indent: number
  // Multi-module: local function name → mangled WAT name
  nameMap: Map<string, string>
  // Track whether __mul_hi helper is needed
  needsMulHi?: boolean
  // Total data section size in bytes (for sizeof(data))
  dataSectionSize?: number
  // When true, asserts call $__assert_fail with source offset
  testMode?: boolean
  // In a test, in the body of another module's inline function put in at a
  // call: that module's path, where its asserts are (failureSites)
  assertPath?: string
  deferFrames?: { defers: AST.Expr[] }[]
  // The loops and dos open around the code being emitted, innermost last
  targets?: BranchTarget[]
  // Calls the checker resolved to something else: the written call → what
  // to compile in its place (see TypeCheckResult.calls)
  calls: Map<AST.CallExpr, AST.CallExpr | AST.TupleExpr>
  // Which element of a tuple gives each field, where that is not the one at
  // the field's place (see TypeCheckResult.fieldOrder)
  fieldOrder: TypeCheckResult['fieldOrder']
  // The name a function is known by where it is not its own (see
  // TypeCheckResult.funcNames)
  funcNames: TypeCheckResult['funcNames']
  // Scratch locals the current function's code asked for (see scratchLocal).
  scratch?: LocalDecl[]
  // The current function's wasm locals and params, each with the variable
  // part it holds (see claimLocals).
  claimed?: Map<string, string>
  // How many loop conditions the code being emitted is in: code that runs
  // on every pass, outside the loop's body (see letToWat)
  repeated?: number
  // For each block being emitted, the names its lets changed, with what each
  // stood for before (see bodyToWat)
  blockNames?: Map<string, string[] | undefined>[]
  // The locals of the variable an `if let` binds, which is seen only in its
  // then-branch (see withBinding).
  bindings?: Map<AST.IfExpr | AST.ElifBranch, string[]>
  // The variables a `let` or a `for` declares, with their locals: from there
  // on its names stand for them (see letToWat, forToWat).
  declared?: Map<AST.LetStmt | AST.ForStmt, [string, string[]][]>
  // Indexes that aren't known to be in range, read as an optional (see
  // TypeCheckResult.unproven): checked, none when out of range.
  unproven: Set<AST.IndexExpr>
  proven: Set<AST.IndexExpr>
  // Places in memory that stand for their address (see
  // TypeCheckResult.addressed).
  addressed: Set<AST.Expr>
  // `mut` literals laid out where a pointer is wanted (see
  // TypeCheckResult.cells)
  cells: Map<AST.Expr, RT.PointerRT>
  // Range assignments that fill (see TypeCheckResult.fills)
  fills: Set<AST.SliceExpr>
  // Range copies of lengths compared at run time (see TypeCheckResult.lengthChecked)
  lengthChecked: Set<AST.SliceExpr>
  // Range assignments whose bytes memory holds (see TypeCheckResult.countFits)
  countFits: Set<AST.SliceExpr>
  // The if let chains that take every variant apart (TypeCheckResult.exhaustive)
  exhaustive: TypeCheckResult['exhaustive']
  traps: TypeCheckResult['traps']
  exitingCondition: TypeCheckResult['exitingCondition']
  // The calls that pass captured variables (see TypeCheckResult.nestedCalls)
  nestedCalls: TypeCheckResult['nestedCalls']
  // The registers of the variables the nested function being emitted takes
  // as captures, by variable (CapturedVar.id, N21)
  captureRegs?: Map<number, string[]>
  // What each exit of the function being emitted gives back after its own
  // results: the registers of the variables it writes (N25)
  writesBack?: string
  // Reads at a bare return, before running any defers.
  resultGets?: string
  // In the body of an inline function put in at a call (inlineCallToWat):
  // the block a return leaves, with the value, where it is not the last
  // statement of the body (`tail`), and whether a return went there.
  inlineExit?: { label: string; tail: AST.ReturnStmt | null; used: boolean }
  // The return that is a function's last statement: its value falls off the
  // end of the body, with no (return) (#605)
  tailReturn?: AST.ReturnStmt | null
  // The names of the locals the function being emitted declares, which the
  // locals of an inline function put in at a call keep apart from
  localNames?: Set<string>
  // The inline functions a call may name, by wasm name (inlineTargetsOf)
  inlined: Map<string, InlineTarget>
  // What each function declaration or import is (TypeCheckResult.funcSyms),
  // and the function a call outside an instance calls, by where the checker
  // recorded the callee's definition: by name, the last function a test
  // declares or imports under a name has it (#74)
  funcSyms?: TypeCheckResult['funcSyms']
  funcAt?: Map<number, CheckSymbol>
  symbolRefs?: TypeCheckResult['symbolRefs']
  // The variant each variant value and constructor is, its payload, and the
  // variant each variant pattern names (see TypeCheckResult.variants,
  // payloads and patternVariants)
  variants?: Map<AST.Expr, number>
  payloads?: Map<AST.CallExpr, AST.TupleExpr>
  patternVariants?: Map<AST.LetPattern, number>
  // The locals of each name a variant pattern binds, by where it is written
  // (see collectLocals)
  patternLocals?: Map<number, string[]>
  // Set while a function whose code, as written first, nests more than
  // MAX_NESTED_DEPTH deep is written again: each chain of tests then takes
  // the form that nests less (see testChain, funcToWat).
  shallow?: boolean
}

function createContext(checkResult: TypeCheckResult, literalRefs: Map<number, { ptr: number; len: number }>, nameMap?: Map<string, string>, dataSectionSize?: number): CodegenContext {
  return {
    types: checkResult.types,
    exprTypes: checkResult.exprTypes,
    coercions: checkResult.coercions,
    constants: checkResult.constants,
    symbols: checkResult.symbols,
    locals: new Map(),
    params: new Map(),
    literalRefs,
    indent: 0,
    nameMap: nameMap ?? new Map(),
    dataSectionSize,
    calls: checkResult.calls,
    fieldOrder: checkResult.fieldOrder,
    funcNames: checkResult.funcNames,
    unproven: checkResult.unproven,
    proven: checkResult.proven,
    addressed: checkResult.addressed,
    cells: checkResult.cells,
    fills: checkResult.fills,
    lengthChecked: checkResult.lengthChecked,
    countFits: checkResult.countFits,
    exhaustive: checkResult.exhaustive,
    traps: checkResult.traps,
    exitingCondition: checkResult.exitingCondition,
    nestedCalls: checkResult.nestedCalls,
    funcSyms: checkResult.funcSyms,
    funcAt: funcsByPlace(checkResult),
    symbolRefs: checkResult.symbolRefs,
    variants: checkResult.variants,
    payloads: checkResult.payloads,
    patternVariants: checkResult.patternVariants,
    inlined: inlineTargetsOf(checkResult, literalRefs, nameMap, dataSectionSize),
  }
}

// Each function the module or a test declares or imports, by where the
// checker recorded its definition (see CodegenContext.funcAt)
const funcsByPlaceCache = new WeakMap<TypeCheckResult, Map<number, CheckSymbol>>()
function funcsByPlace(checkResult: TypeCheckResult): Map<number, CheckSymbol> {
  let found = funcsByPlaceCache.get(checkResult)
  if (!found) {
    found = new Map([...(checkResult.funcSyms ?? [])].map(([decl, sym]) => [decl.span.start, sym]))
    funcsByPlaceCache.set(checkResult, found)
  }
  return found
}

// A scratch local or label is named after the place in the source that needs
// it. In an instance that is the place in the generic, not the offset of the
// instance's private copy, which depends on how many instances were asked for
// before it: the text of a function must not change with unrelated code.
// Within one function the two are equally unique.
const scratchId = (offset: number): number => offset % INSTANCE_STRIDE

// A loop or do that a break or continue can go to: the labels a branch to
// its end and to its head go to, and the defer frames open where it starts.
// A loop starts before its header, outside all blocks it owns.
interface BranchTarget {
  kind: 'loop' | 'do'
  name: string | null
  breakTo: string
  continueTo: string | null
  depth: number
  iterable?: { breaks: boolean; continues: boolean }
  // Whether a break goes to it
  broken?: boolean
}

// A label the user names is $name, the name it has, and its loop's end
// $name.break: a dot is in no name. The compiler's own labels are keywords
// ($break, $continue, $do) or start with __ ($__next), as no name does, so
// none of them hides a user's.

// === Type Mapping ===

/**
 * Convert a resolved type to WASM type string(s).
 * Primitives map to i32/i64/f32/f64.
 * Tuples flatten to multiple values.
 * Comptime types should have been concretized before calling this.
 */
export function typeToWasm(t: ResolvedType): string[] {
  return wasmTypes(t)
}

/**
 * Get the single WASM type for a resolved type.
 * For multi-value types (tuples), returns the first type.
 */
// The value a wasm type starts as: zero
export function zeroOf(wasmType: string): string {
  return `(${wasmType}.const 0)`
}

function typeToWasmSingle(t: ResolvedType): string {
  const types = typeToWasm(t)
  if (types.length === 0) {
    throw new Error('Expected non-void type')
  }
  return types[0]
}

// === Source Marks ===

// Where marks of the source go, in the second run a source map takes
// (marks.ts); null in any other, whose text has none.
let marks: Marks | null = null

// The WAT of an expression, marked as it; or, given a statement, a condition
// or a declaration, as that (`whole`), which every instruction in it without
// a mark of its own then belongs to.
function marked(wat: string, node: Parameters<Marks['of']>[0], whole = true): string {
  return marks && wat ? putMark(wat, marks.of(node, whole, scratchId), whole) : wat
}

// === Expression Codegen ===

export function exprToWat(expr: AST.Expr, ctx: CodegenContext): string {
  return marked(exprWithoutMark(expr, ctx), expr, false)
}

function exprWithoutMark(expr: AST.Expr, ctx: CodegenContext): string {
  // A `mut` literal laid out where a pointer is wanted is its cell's
  // address, its value stored there first where part of it is only known
  // when the program runs, as for `&` of a literal.
  const cell = ctx.cells?.get(expr)
  if (cell) {
    const literal = addressedLiteral(expr)
    const ref = ctx.literalRefs.get(literal.span.start)
    if (!ref) throw new Error(`Missing the cell of a mut literal at offset ${literal.span.start}`)
    if (!isRuntimeExpr(literal, ctx)) return `(i32.const ${ref.ptr})`
    const stores = cellStores(literal, cell.pointee, ref.ptr, ctx) ?? storeToMemory(cell.pointee, `(i32.const ${ref.ptr})`, exprValueToWat(expr, ctx), ctx)
    return `${stores}\n(i32.const ${ref.ptr})`
  }
  // none, cast or annotated, converted to another optional is that one's
  // none: constants, also in a global's initializer
  const to = ctx.coercions.get(expr)
  if (to && RT.isOptional(to)) {
    let bare: AST.Expr = expr
    while (bare.kind === 'CastExpr' || bare.kind === 'AnnotationExpr' || bare.kind === 'GroupExpr') bare = bare.expr
    if (isNoneLiteral(bare)) return noneOf(to)
  }
  return widenedValue(expr, ctx).wat
}

const CONSTANT = /^\((?:[if](?:32|64)\.const|ref\.func) [^\s()]+\s*\)$/

// Every implicit widening happens here: the checker says which expressions
// meet a wider type (as an operand, an argument, an initializer, a branch).
// Keep the original read too: min and max can repeat a plain read.
function widenedValue(expr: AST.Expr, ctx: CodegenContext): { raw: string; wat: string } {
  const to = ctx.coercions.get(expr)
  const from = to && lookupExprType(expr, ctx)
  if (from && to && RT.intBitWidth(to) === 64) {
    const fused = narrowToI64(expr, from, ctx)
    if (fused) return { raw: fused, wat: fused }
  }
  const raw = exprValueToWat(expr, ctx)
  // An integer up to 32 bits already fills its i32: widening one within that
  // costs nothing.
  // A ?*[N]T made a ?[]T is two i32s as the slice is, and still converted
  const toSlice = !!to && !!from && unwrap(to).kind === 'slice' && unwrap(from).kind === 'pointer'
  if (!to || !from || (!toSlice && typeToWasm(from).join() === typeToWasm(to).join())) return { raw, wat: raw }
  // A folded widening is itself a constant, as a global initializer requires.
  const value = ctx.constants.get(expr)
  const widened = value && constantToWat(value, to, ctx)
  return { raw, wat: widened ?? emitConversion(raw, from, to, ctx) }
}

function exprValueToWat(expr: AST.Expr, ctx: CodegenContext): string {
  // A fold has the expression's own type. Its caller applies the widening.
  const value = ctx.constants.get(expr)
  const type = value && lookupExprType(expr, ctx)
  if (value && type) {
    const folded = constantToWat(value, type, ctx)
    if (folded) return folded
  }
  // A place in memory reached through its address (p.items[i], &p.pos) is
  // that address: nothing is loaded.
  if (ctx.addressed.has(expr)) {
    const address = lvalueAddressOf(expr, ctx)
    if (address === null) throw new Error(`Cannot find the address of this place at offset ${expr.span.start}`)
    return address
  }
  switch (expr.kind) {
    case 'LiteralExpr':
      return literalToWat(expr, ctx)
    case 'IdentExpr':
      return identToWat(expr, ctx)
    case 'BinaryExpr':
      return binaryToWat(expr, ctx)
    case 'UnaryExpr':
      return unaryToWat(expr, ctx)
    case 'CallExpr':
      return callToWat(expr, ctx)
    case 'MemberExpr':
      return memberToWat(expr, ctx)
    case 'IndexExpr':
      return indexToWat(expr, ctx)
    case 'SliceExpr':
      return sliceToWat(expr, ctx)
    case 'CoalesceExpr':
      return coalesceToWat(expr, ctx)
    case 'IfExpr':
      return ifExprToWat(expr, ctx)
    case 'TupleExpr':
      return tupleToWat(expr, ctx)
    case 'GroupExpr':
      return exprToWat(expr.expr, ctx)
    case 'CastExpr':
      return castToWat(expr, ctx)
    case 'AnnotationExpr': {
      const annType = lookupExprType(expr, ctx)
      if (annType?.kind === 'slice') {
        const inner = expr.expr
        const ref = ctx.literalRefs.get(inner.span.start)
        if (ref) return literalSliceToWat(ref, annType)
      }
      return exprToWat(expr.expr, ctx)
    }
    case 'ArrayExpr':
      return arrayToWat(expr, ctx)
    case 'RepeatExpr':
      return repeatToWat(expr, ctx)
    case 'SizeofExpr':
      return sizeofToWat(expr, ctx)
    default:
      throw new Error(`Unhandled expression kind: ${(expr as AST.Expr).kind}`)
  }
}

function literalToWat(expr: AST.LiteralExpr, ctx: CodegenContext): string {
  const lit = expr.value

  switch (lit.kind) {
    case 'none': {
      const type = lookupExprType(expr, ctx)
      if (!type) throw new Error(`Missing type for none at offset ${expr.span.start}`)
      return noneOf(type)
    }
    case 'int': {
      // Type must be concretized before codegen
      const type = lookupExprType(expr, ctx)
      if (!type) {
        throw new Error(`Missing type for integer literal at offset ${expr.span.start}`)
      }
      const wt = typeToWasmSingle(type)
      const np = wideIntParts(type)
      if (np > 0) {
        const val = BigInt(lit.value)
        const parts: string[] = []
        for (let i = 0; i < np; i++) {
          parts.push(`(i64.const ${BigInt.asIntN(64, (val >> BigInt(i * 64)) & 0xFFFFFFFFFFFFFFFFn)})`)
        }
        return parts.join(' ')
      }
      return `(${wt}.const ${lit.value})`
    }

    case 'float': {
      const type = lookupExprType(expr, ctx)
      if (!type) {
        throw new Error(`Missing type for float literal at offset ${expr.span.start}`)
      }
      const wt = typeToWasmSingle(type)
      return `(${wt}.const ${floatConstText(wt, lit)})`
    }

    case 'bool':
      return `(i32.const ${lit.value ? 1 : 0})`

    case 'string': {
      const ref = ctx.literalRefs.get(expr.span.start)
      if (ref) {
        const type = lookupExprType(expr, ctx)
        if (type?.kind === 'slice') {
          return literalSliceToWat(ref, type)
        }
        return `(i32.const ${ref.ptr})`
      }
      return `(i32.const 0)`
    }
  }
}

// A float constant of a wasm type as WAT writes it. An f32 is the f32 the
// compiler holds, as data lays it out (the f32 nearest the decimals written,
// ties to even), in text that reads back as exactly that f32: an f64's
// shortest text may lie on the other side of the midpoint of two f32s, and
// wabt would round it to the other (1.000000059604644775390625, halfway
// between 1 and the next f32, is 1, and the f64's text 1.0000000596046448
// would be the next).
function floatConstText(wt: string, value: { value: number; f32?: number; nanBits?: bigint }): string {
  if (value.nanBits !== undefined) {
    const bits = nanBitsAt(value.nanBits, wt === 'f32')
    const sign = bits >> (wt === 'f32' ? 31n : 63n)
    const payload = BigInt.asUintN(wt === 'f32' ? 23 : 52, bits)
    return `${sign ? '-' : ''}nan:0x${payload.toString(16)}`
  }
  return floatText(wt === 'f32' ? f32Of(value) : value.value)
}

// A literal that lies in the data section, as the slice over all of it.
function literalSliceToWat(ref: DataRef, type: RT.SliceRT): string {
  return `(i32.const ${ref.ptr}) (i32.const ${literalLength(ref, type.element)})`
}

// === Enums in registers ===

// The enum a value of an enum type is
function enumOf(type: ResolvedType | undefined): RT.EnumRT {
  const e = type && unwrap(type)
  if (e?.kind !== 'enum') throw new Error(`not an enum: ${type ? RT.typeToString(type) : 'no type'}`)
  return e
}

// A value of wasm type `from` put into a slot of type `to` (into) or taken
// out of it (out), bit for bit (reference 2.9). A constant is converted when
// the program is compiled, to the bits the conversion gives at run time: a
// global's initializer is a constant instruction.
function toSlot(wat: string, from: string, to: string, way: 'into' | 'out'): string {
  const ops = RT.slotConversion(from, to)[way]
  if (ops.length === 0) return wat
  const folded = foldConversion(wat, ops)
  if (folded) return folded
  return ops.reduce((inner, op) => `(${op} ${inner})`, wat)
}

// A constant instruction with the conversions applied, or null where `wat`
// is no constant
function foldConversion(wat: string, ops: string[]): string | null {
  const m = /^\(([if](?:32|64))\.const ([^\s()]+)\)$/.exec(wat)
  if (!m) return null
  const view = new DataView(new ArrayBuffer(8))
  let type = m[1]
  let bits: bigint
  if (type === 'i32' || type === 'i64') bits = BigInt.asUintN(type === 'i32' ? 32 : 64, BigInt(m[2]))
  else if (m[2].includes('nan:')) {
    const sign = m[2].startsWith('-') ? 1n : 0n
    const payload = BigInt(m[2].split(':')[1])
    bits = type === 'f32' ? (sign << 31n) | 0x7f800000n | payload : (sign << 63n) | 0x7ff0000000000000n | payload
  } else {
    const text = m[2]
    const v = text === 'nan' ? Number.NaN : text === 'inf' ? Infinity : text === '-inf' ? -Infinity : Number(text)
    if (type === 'f32') {
      view.setFloat32(0, v, true)
      bits = BigInt(view.getUint32(0, true))
    } else {
      view.setFloat64(0, v, true)
      bits = view.getBigUint64(0, true)
    }
  }
  for (const op of ops) {
    switch (op) {
      case 'i64.extend_i32_u':
        type = 'i64'
        break
      case 'i32.wrap_i64':
        bits = BigInt.asUintN(32, bits)
        type = 'i32'
        break
      case 'i64.reinterpret_f64':
      case 'i32.reinterpret_f32':
        type = op.slice(0, 3)
        break
      case 'f64.reinterpret_i64':
      case 'f32.reinterpret_i32':
        type = op.slice(0, 3)
        break
      default:
        return null
    }
  }
  if (type === 'i32') return `(i32.const ${BigInt.asIntN(32, bits)})`
  if (type === 'i64') return `(i64.const ${BigInt.asIntN(64, bits)})`
  if (type === 'f32') {
    view.setUint32(0, Number(bits), true)
    const value = view.getFloat32(0, true)
    return `(f32.const ${floatConstText(type, { value, nanBits: Number.isNaN(value) ? bits : undefined })})`
  }
  view.setBigUint64(0, bits, true)
  const value = view.getFloat64(0, true)
  return `(f64.const ${floatConstText(type, { value, nanBits: Number.isNaN(value) ? bits : undefined })})`
}

const floatText = (v: number) => (Number.isNaN(v) ? 'nan' : !Number.isFinite(v) ? (v > 0 ? 'inf' : '-inf') : Object.is(v, -0) ? '-0' : `${v}`)

// Values on the stack in wasm types `from`, put each into its slot `to`
// (3.4 of the reference): where the value is written so that its parts are
// separate expressions, each part with its conversion; where it is one whole
// (a call, an if, a load), as it is if no part needs converting, and else
// through scratch locals, one per value, last value first.
function intoSlots(wat: string, from: string[], to: string[], ctx: CodegenContext): string {
  if (from.length === 1) return toSlot(wat, from[0], to[0], 'into')
  const parts = trySplitMultiValue(wat, from.length)
  if (parts) return parts.map((part, i) => toSlot(part, from[i], to[i], 'into')).join(' ')
  if (from.every((w, i) => w === to[i])) return wat
  const temps = from.map((w) => scratchLocal(ctx, w))
  return [
    wat,
    ...[...temps].reverse().map((t) => `(local.set ${t})`),
    temps.map((t, i) => toSlot(`(local.get ${t})`, from[i], to[i], 'into')).join(' '),
  ].join('\n')
}

// A variant as a value in registers: its tag constant, then its payload's
// values, in the order written, each put in its slot, then a zero for each
// slot its payload does not reach.
function variantToWat(expr: AST.Expr, k: number, payload: AST.TupleExpr | null, ctx: CodegenContext): string {
  const e = enumOf(lookupExprType(expr, ctx))
  const slots = RT.enumSlots(e)
  const out = [`(i32.const ${k})`]
  let at = 0
  const fields = e.variants[k].fields ?? []
  if (payload && fields.length > 0) {
    if (ctx.fieldOrder.has(payload)) {
      // Given by name in another order: computed as written, each value then
      // going to its field (the tuple of the payload), as one whole.
      const from = fields.flatMap((f) => typeToWasm(f.type))
      out.push(intoSlots(tupleToWat(payload, ctx), from, slots.slice(0, from.length), ctx))
      at = from.length
    } else {
      fields.forEach((f, j) => {
        const value = argValue(payload.elements[j])
        if (!value) throw new Error(`Missing value for field ${j} of ${e.variants[k].name}`)
        const from = typeToWasm(f.type)
        out.push(intoSlots(exprToWat(value, ctx), from, slots.slice(at, at + from.length), ctx))
        at += from.length
      })
    }
  }
  for (const slot of slots.slice(at)) out.push(zeroOf(slot))
  return out.join(' ')
}

// What a name is where it is used: a def, a data block or a global a test
// declares or imports is the test's (`name$offset`, where the checker found
// it declared), and any other name of the module the module's. By name alone
// it would be the module's above the test's declaration too, or another test's.
function namedSymbol(expr: AST.IdentExpr, ctx: CodegenContext): CheckSymbol | undefined {
  const def = expr.span.start < INSTANCE_STRIDE ? ctx.symbolRefs?.get(expr.span.start) : undefined
  return (def !== undefined ? ctx.symbols.get(`${expr.name}$${def}`) : undefined) ?? ctx.symbols.get(expr.name)
}

// The global an import declares: one a test imports is known by where it is
// imported (namedSymbol)
function importedGlobal(item: AST.ImportGlobal, symbols: Map<string, CheckSymbol>): CheckSymbol | undefined {
  return symbols.get(`${item.ident}$${item.span.start}`) ?? symbols.get(item.ident)
}

function identToWat(expr: AST.IdentExpr, ctx: CodegenContext): string {
  const name = expr.name

  // A unit variant: its tag, and a zero for each slot
  const variant = ctx.variants?.get(expr)
  if (variant !== undefined) return variantToWat(expr, variant, null, ctx)

  // Check locals first (includes params)
  const localNames = ctx.locals.get(name) ?? ctx.params.get(name)
  if (localNames) {
    if (localNames.length === 1) {
      return `(local.get $${localNames[0]})`
    }
    // Multiple values (flattened struct) - return all
    return localNames.map((n) => `(local.get $${n})`).join(' ')
  }

  // Check module symbols
  const sym = namedSymbol(expr, ctx)
  if (sym) {
    if (sym.kind === 'func') {
      const watName = ctx.nameMap.get(name) ?? name
      return `(ref.func $${watName})`
    }
    if (sym.kind === 'global') {
      return registersToWat(registersOf(expr, ctx) as Registers, expr.span.start)
    }
    if (sym.kind === 'def') {
      // Compile-time constant - inline the value
      const val = sym.value
      if (val.kind === 'int') {
        const wt = typeToWasmSingle(sym.type)
        return `(${wt}.const ${val.value})`
      }
      if (val.kind === 'float') {
        const wt = typeToWasmSingle(sym.type)
        return `(${wt}.const ${floatConstText(wt, val)})`
      }
      if (val.kind === 'bool') {
        return `(i32.const ${val.value ? 1 : 0})`
      }
      if (val.kind === 'data_ptr') {
        const ref = ctx.literalRefs.get(val.id)
        if (ref) {
          const type = unwrap(sym.type)
          if (type.kind === 'slice') {
            return literalSliceToWat(ref, type)
          }
          return `(i32.const ${ref.ptr})`
        }
        return `(i32.const 0)`
      }
    }
  }

  // The checker refuses a name it does not know, so nothing that is compiled
  // comes here. Emitting a zero instead would hide the day something does.
  throw new Error(`Unknown identifier '${name}' at offset ${expr.span.start}`)
}

// === Narrow integers ===
//
// A u8, i8, u16 or i16 lives in a wasm i32. A variable always holds it
// normalized: zero-extended (unsigned) or sign-extended (signed), so it can
// be compared, widened or used as an address as it is. Inside an expression
// an operation whose result's low bits depend only on its operands' low bits
// (LOW_BITS_OPS, unary - and ~, a cast that narrows) takes its operands as
// they are and leaves its result as it is, with stale high bits; the value is
// normalized once, where the expression's value is used (exprToWat), or not
// at all where it is stored to memory by store8 or store16.

// A narrow value's code, and whether its i32 is normalized
interface Narrow {
  wat: string
  clean: boolean
}

const NARROW_RANGE: Readonly<Record<string, readonly [number, number]>> = {
  u8: [0, 255], i8: [-128, 127], u16: [0, 65535], i16: [-32768, 32767],
}

const narrowBits = (name: string): number => (name.endsWith('8') ? 8 : 16)

// The narrow integer type a type is, or null
function narrowName(type: ResolvedType | undefined): string | null {
  const u = type && unwrap(type)
  return u?.kind === 'primitive' && u.name in NARROW_RANGE ? u.name : null
}

// Whether every value of `from` (a narrow type or a bool) is one of the
// narrow type `to`, so a normalized `from` is a normalized `to`. A bool is
// taken to be any byte, as a load8_u of a byte that is no 0 or 1 gives one.
function fitsNarrow(from: ResolvedType, to: string): boolean {
  const u = unwrap(from)
  const range = u.kind === 'primitive' ? (u.name === 'bool' ? [0, 255] : NARROW_RANGE[u.name]) : undefined
  return !!range && range[0] >= NARROW_RANGE[to][0] && range[1] <= NARROW_RANGE[to][1]
}

// The low bits of these operators' results depend only on the low bits of
// their operands (of the left one for <<).
const LOW_BITS_OPS: ReadonlySet<string> = new Set(['+', '-', '*', '&', '|', '^', '<<'])

// Normalizes an i32 to the narrow type it holds: a mask for an unsigned one,
// a sign extension for a signed one. Any other type is left as it is.
function truncateSubWord(wat: string, type: ResolvedType): string {
  switch (narrowName(type)) {
    case 'u8': return `(i32.and ${wat} (i32.const 255))`
    case 'i8': return `(i32.extend8_s ${wat})`
    case 'u16': return `(i32.and ${wat} (i32.const 65535))`
    case 'i16': return `(i32.extend16_s ${wat})`
    default: return wat
  }
}

const settle = (value: Narrow, type: ResolvedType): string => (value.clean ? value.wat : truncateSubWord(value.wat, type))

// An expression's value in the narrow type `type`, whose high bits may be
// stale: for an operation whose low bits need only its operands' (and a
// cast that narrows), the operation alone. Anything else is its value,
// normalized.
function narrowOf(expr: AST.Expr, type: ResolvedType, ctx: CodegenContext): Narrow {
  const name = narrowName(type)
  // A widening, a folded constant or a place met by its address is the
  // value exprToWat gives.
  const plain = !name || ctx.coercions.has(expr) || ctx.constants.has(expr) || !!ctx.cells?.has(expr) || ctx.addressed.has(expr)
  // Parentheses: (a + b) is a tuple of one value.
  const inner = expr.kind === 'GroupExpr' ? expr.expr
    : expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name ? expr.elements[0].value : null
  if (!plain && inner) return narrowOf(inner, type, ctx)
  const raw = plain || narrowName(lookupExprType(expr, ctx)) !== name ? null
    : expr.kind === 'BinaryExpr' ? lowBitsBinary(expr, ctx)
    : expr.kind === 'UnaryExpr' ? lowBitsUnary(expr, type, ctx)
    : expr.kind === 'CastExpr' && !castPromise(expr, ctx) ? narrowCast(expr, type, ctx)
    : null
  return raw ?? { wat: exprToWat(expr, ctx), clean: true }
}

// -x and ~x of a narrow integer, the operand as it is and the result too;
// null for any other operator
function lowBitsUnary(expr: AST.UnaryExpr, type: ResolvedType, ctx: CodegenContext): Narrow | null {
  if ((expr.op !== '-' && expr.op !== '~') || !narrowName(type)) return null
  const operand = narrowOf(expr.operand, type, ctx)
  if (expr.op === '-') return { wat: `(i32.sub (i32.const 0) ${operand.wat})`, clean: false }
  // The complement of a sign-extended value is sign-extended.
  return { wat: `(i32.xor ${operand.wat} (i32.const -1))`, clean: operand.clean && isSigned(type) }
}

// A cast to the narrow integer `type`; null where the operand's type is not known
function narrowCast(expr: AST.CastExpr, type: ResolvedType, ctx: CodegenContext): Narrow | null {
  const from = lookupExprType(expr.expr, ctx)
  const name = narrowName(type)
  if (!from || !name) return null
  const fromName = narrowName(from)
  // A cast to a type as wide or narrower keeps low bits alone; one that
  // widens reads the high bits too.
  const inner = fromName && narrowBits(fromName) >= narrowBits(name)
    ? narrowOf(expr.expr, from, ctx)
    : { wat: exprToWat(expr.expr, ctx), clean: true }
  return narrowConversion(inner, from, type)
}

// `left op right` for an operator of LOW_BITS_OPS whose result is a narrow
// integer, its operands as they are and its result too; null for any other.
function lowBitsBinary(expr: AST.BinaryExpr, ctx: CodegenContext): Narrow | null {
  const type = lookupExprType(expr, ctx)
  if (!LOW_BITS_OPS.has(expr.op) || !type || !narrowName(type)) return null
  const left = narrowOf(expr.left, type, ctx)
  if (expr.op === '<<') {
    const count = shiftCountToWat(countToWat(expr.right, type, false, ctx), valueType(expr.right, ctx), type)
    return { wat: `(i32.shl ${left.wat} ${count})`, clean: false }
  }
  const right = narrowOf(expr.right, type, ctx)
  return { wat: `(${binaryInstruction(expr.op, type)} ${left.wat} ${right.wat})`, clean: bitwiseClean(expr.op, type, left, right) }
}

// A shift's count, before shiftCountToWat. An i32 or i64 shift reads only
// its count's low 5 or 6 bits, which a narrow count holds as they are; a wide
// shift, and an exact one (which compares the count with the width), read
// them all.
function countToWat(count: AST.Expr, type: ResolvedType, exact: boolean, ctx: CodegenContext): string {
  const countType = valueType(count, ctx)
  if (exact || !countType || wideIntParts(type) > 0 || !['i32', 'i64'].includes(typeToWasm(type).join())) return exprToWat(count, ctx)
  return narrowOf(count, countType, ctx).wat
}

// Whether a bitwise operation on these operands leaves its result normalized:
// on two normalized operands, as an and with one normalized unsigned operand
function bitwiseClean(op: string, type: ResolvedType, left: Narrow, right: Narrow): boolean {
  if (op === '&' && !isSigned(type)) return left.clean || right.clean
  return (op === '&' || op === '|' || op === '^') && left.clean && right.clean
}

// A conversion to a narrow integer, of a value whose high bits may be stale
// where `from` is a narrow type at least as wide; null where `to` is no
// narrow integer.
function narrowConversion(inner: Narrow, from: ResolvedType, to: ResolvedType): Narrow | null {
  const name = narrowName(to)
  if (!name) return null
  if (isFloat(from)) {
    return { wat: `(i32.trunc_${typeToWasmSingle(from)}_${isSigned(to) ? 's' : 'u'} ${inner.wat})`, clean: false }
  }
  // A ranged value the target holds whole is one of its values already, in
  // the low bits it keeps: nothing to mask (2.10). A u64#256 wraps to a u8.
  const f = unwrap(from)
  const t = unwrap(to)
  const held = f.kind === 'primitive' && t.kind === 'primitive' && RT.holdsRange(t, f)
  const fromWide = wideIntParts(from)
  if (fromWide > 0) {
    // Narrowing keeps the low limb: drop the others off the top of the stack.
    return { wat: `${inner.wat} ${Array(fromWide - 1).fill('(drop)').join(' ')} (i32.wrap_i64)`, clean: held }
  }
  if (typeToWasmSingle(from) === 'i64') return { wat: `(i32.wrap_i64 ${inner.wat})`, clean: held }
  return { wat: inner.wat, clean: inner.clean && (held || fitsNarrow(from, name)) }
}


function wideIntParts(t: ResolvedType): number {
  const u = unwrap(t)
  if (u.kind !== 'primitive') return 0
  const size = primitiveByteSize(u)
  if (size !== null && size >= 16) return size / 8
  return 0
}

const limbs = (op: string) => (l: string[], r: string[]) => l.map((x, i) => `(i64.${op} ${x} ${r[i]})`).join(' ')
const limbsEqual = (l: string[], r: string[]) => l.map((x, i) => `(i64.eq ${x} ${r[i]})`).reduce((a, b) => `(i32.and ${a} ${b})`)
const INLINE_WIDE_OPS: Partial<Record<string, (l: string[], r: string[]) => string>> = {
  '&': limbs('and'),
  '|': limbs('or'),
  '^': limbs('xor'),
  '==': limbsEqual,
  '!=': (l, r) => `(i32.eqz ${limbsEqual(l, r)})`,
}

function trySplitMultiValue(wat: string, n: number): string[] | null {
  try {
    return splitMultiValue(wat, n)
  } catch {
    return null
  }
}

// The wide-integer helper for a binary operator.
// A wide integer is unsigned: u128, u256 or u512.
function wideBinaryOp(op: string, type: ResolvedType): WideBinaryOp {
  const ops: Record<string, WideBinaryOp> = {
    '+': 'add', '-': 'sub', '*': 'mul',
    '&': 'and', '|': 'or', '^': 'xor',
    '<<': 'shl', '>>': 'shr_u', '>>>': 'rotr', '<<<': 'rotl',
    '==': 'eq', '!=': 'ne',
    '<': 'lt_u', '>': 'gt_u', '<=': 'le_u', '>=': 'ge_u',
  }
  const helper = ops[op]
  if (!helper) throw new Error(`operator '${op}' on ${RT.typeToString(type)} is not supported yet`)
  return helper
}

// A fresh wasm local for a value that has to wait while other code runs: an
// address that is used several times, or values that come off the stack in an
// order they can't be used in. Each has its own name, so their uses can nest.
function scratchLocal(ctx: CodegenContext, wasmType: string): string {
  if (!ctx.scratch) ctx.scratch = []
  const name = `__tmp_${ctx.scratch.length}`
  ctx.scratch.push({ name, type: wasmType })
  return `$${name}`
}

// Tests tried in turn, as a load of an enum, a store of one and an if try
// them, are ifs each in the else of the one before, up to this many. Text
// tools read nested code to a depth of only about 150 (wabt, which the
// command line assembles with, reads about 150 ifs or blocks one inside
// another), so a longer chain is written flat: in one block, each if leaving
// it with its value.
const MAX_NESTED_TESTS = 64
// So is a chain that, nested, would put what it holds deeper than this, and a
// function whose code would nest deeper than this is written again with each
// chain in the form that nests less (see funcToWat).
const MAX_NESTED_DEPTH = 100

// How many ifs, blocks and loops of some WAT are inside one another, at most.
function controlDepth(wat: string): number {
  if (!/\((?:if|block|loop)\b/.test(wat)) return 0
  const open: boolean[] = []
  let depth = 0
  let max = 0
  for (let i = 0; i < wat.length; i++) {
    const c = wat[i]
    if (c === '"') {
      // A string's bytes are no code
      for (i++; i < wat.length && wat[i] !== '"'; i++) if (wat[i] === '\\') i++
    } else if (c === ';' && wat[i + 1] === ';') {
      while (i < wat.length && wat[i] !== '\n') i++
    } else if (c === '(') {
      const control = /^(?:if|block|loop)\b/.test(wat.slice(i + 1, i + 7))
      open.push(control)
      if (control && ++depth > max) max = depth
    } else if (c === ')') {
      if (open.pop()) depth--
    }
  }
  return max
}

// The deepest a function's code can nest. wabt, which the command line
// assembles with, reads nested code on a stack of its own, and code nested
// deeper than it holds makes wabt fail, or never finish. Each instruction on
// the way to the deepest one counts what wabt's stack was seen to take for it
// at most, with a little to spare: a block or a loop 50, an if 46 (wabt
// reads one if inside another 154 deep, a block 141 deep where its label is
// used), any other instruction 30 (243 deep), and so does a block or a loop
// that is the condition of an if; an if that is the condition of an if counts
// 28 (an `a || b || c` chain: wabt reads 255 of them one inside another). A
// float constant written in decimals counts 1200: wabt reads it with the C
// library's strtod, whose stack frame is large (an f64.const in each of 208
// additions one inside another is as deep as wabt reads, where a local is
// read 243 deep); `nan`, `inf` and hex floats are read by wabt itself and
// count 30. A function nested deeper is one error (NestingLimitError): 151
// ifs, 139 blocks or loops or 233 other instructions, or a mix of them.
export const MAX_NESTING = 7000

// How deep some WAT nests, as MAX_NESTING counts it.
export function nestingOf(wat: string): number {
  // Each open instruction's weight, and for an if whether its condition is
  // still being read (it has had no `then` yet)
  const open: { weight: number; condition: boolean }[] = []
  let depth = 0
  let max = 0
  for (let i = 0; i < wat.length; i++) {
    const c = wat[i]
    if (c === '"') {
      for (i++; i < wat.length && wat[i] !== '"'; i++) if (wat[i] === '\\') i++
    } else if (c === ';' && wat[i + 1] === ';') {
      while (i < wat.length && wat[i] !== '\n') i++
    } else if (c === '(') {
      const word = /^[\w.]*/.exec(wat.slice(i + 1, i + 24))?.[0] ?? ''
      const parent = open[open.length - 1]
      if (parent && (word === 'then' || word === 'else')) parent.condition = false
      const inCondition = parent?.condition === true && !/^(?:result|param|type)$/.test(word)
      let weight = word === 'block' || word === 'loop' ? 50 : word === 'if' ? 46 : /^(?:func|then|else|result|param|local|type)$/.test(word) ? 0 : 30
      if (inCondition && weight > 30) weight = word === 'if' ? 28 : 30
      if ((word === 'f32.const' || word === 'f64.const') && decimalFloat(wat, i + 1 + word.length)) weight = 1200
      open.push({ weight, condition: word === 'if' })
      depth += weight
      if (depth > max) max = depth
    } else if (c === ')') {
      depth -= open.pop()?.weight ?? 0
    }
  }
  return max
}

// Whether the float constant written at `at` (after its instruction's name)
// is in decimals, which wabt reads with strtod: not nan, inf or a hex float.
function decimalFloat(wat: string, at: number): boolean {
  const text = /^\s*([^\s()]*)/.exec(wat.slice(at, at + 64))?.[1] ?? ''
  return !/^[+-]?(?:nan|inf|0x)/.test(text)
}

// A function, or a test, whose code nests deeper than MAX_NESTING: at the
// function's name (or the test's), in the module at `path`.
// An error found where the program is built, not where it is checked: at an
// offset of the module at `path`.
export class BuildError extends Error {
  path?: string
  constructor(message: string, readonly offset: number) {
    super(message)
  }
}

export class NestingLimitError extends BuildError {}

function checkNesting(wat: string, what: string, offset: number): void {
  const nesting = nestingOf(wat)
  if (nesting <= MAX_NESTING) return
  throw new NestingLimitError(
    `${what} nests its code ${nesting} deep in wasm, more than the ${MAX_NESTING} that wasm text tools read (a block or a loop counts 50 and an if 46, 30 and 28 in the condition of an if, a float constant 1200, any other instruction 30): keep fewer loops, ifs and matches one inside another`,
    offset,
  )
}

// Codegen of the module at `path`, which a NestingLimitError says it is in.
function inModule<T>(path: string, write: () => T): T {
  const outer = marks?.path
  const outerModule = modulePath
  if (marks) marks.path = path
  modulePath = path
  try {
    return write()
  } catch (e) {
    if (e instanceof BuildError && e.path === undefined) e.path = path
    throw e
  } finally {
    modulePath = outerModule
    if (marks && outer !== undefined) marks.path = outer
  }
}

// Where the last instruction of some WAT starts, at its top level, when the
// WAT ends with it; -1 when it ends with no instruction of its own.
function lastInstructionAt(wat: string): number {
  let depth = 0
  let start = -1
  let end = -1
  for (let i = 0; i < wat.length; i++) {
    const c = wat[i]
    if (c === '"') {
      for (i++; i < wat.length && wat[i] !== '"'; i++) if (wat[i] === '\\') i++
    } else if (c === ';' && wat[i + 1] === ';') {
      while (i < wat.length && wat[i] !== '\n') i++
    } else if (c === '(') {
      if (depth++ === 0) start = i
    } else if (c === ')') {
      if (--depth === 0) end = i
    } else if (depth === 0 && !/\s/.test(c)) {
      return -1
    }
  }
  return depth === 0 && end === wat.trimEnd().length - 1 ? start : -1
}

// A flat chain that is the last thing `otherwise` does, as an if in the else
// of an if is: its block's instructions, which can go in the block of the
// chain it is the otherwise of, after what comes before it. Its ifs then
// leave that block, with the same values, at the same place, so an if in the
// else of an if in the else of another is no deeper than one.
function flatTail(otherwise: string, resultStr: string): { before: string; inside: string } | null {
  const at = lastInstructionAt(otherwise)
  if (at < 0) return null
  const head = `(block $__tests ${resultStr}\n`
  if (!otherwise.startsWith(head, at)) return null
  return { before: otherwise.slice(0, at).trim(), inside: otherwise.trimEnd().slice(at + head.length, -1) }
}

// Tests tried in turn, each `[test, then]` in order, the first that holds
// giving its `then`, and `otherwise` where none does; `nested` writes the
// chain as ifs each in the else of the one before. More than
// MAX_NESTED_TESTS, or a chain that nested would hold code deeper than
// MAX_NESTED_DEPTH, are flat where that nests less: a block of ifs, each
// `then` followed by a br out of it with its value, then `otherwise` (the
// instructions of a flat chain it ends with put in the block itself). A
// label inside a `then` is its own block's (a label shadows the one outside
// it). In a function written again to nest less (ctx.shallow), each chain is
// in the form that nests less.
// A test of a chain: the test, what runs where it holds, and what runs before
// it (none where absent).
type ChainTest = [test: string, then: string, setup?: string]

function testChain(
  tests: ChainTest[],
  otherwise: string,
  resultStr: string,
  nested: (test: string, then: string, rest: string, setup: string) => string,
  ctx: CodegenContext,
): string {
  if (tests.length === 0) return otherwise
  const holds = tests.map(([test, then, setup = '']) => Math.max(controlDepth(setup), controlDepth(test), controlDepth(then)))
  const asNested = Math.max(tests.length + controlDepth(otherwise), ...holds.map((d, k) => k + 1 + d))
  const tail = flatTail(otherwise, resultStr)
  const last = tail ? Math.max(controlDepth(tail.before), controlDepth(tail.inside)) : controlDepth(otherwise)
  const asFlat = 1 + Math.max(last, ...holds.map((d) => 1 + d))
  const nest = ctx.shallow
    ? asNested <= asFlat
    : (tests.length <= MAX_NESTED_TESTS && asNested <= MAX_NESTED_DEPTH) || asNested < asFlat
  if (nest) return tests.reduceRight((rest, [test, then, setup = '']) => nested(test, then, rest, setup), otherwise)
  const ifs = tests.map(([test, then, setup]) => `${setup ? `${setup}\n` : ''}(if ${test} (then ${then} (br $__tests)))`)
  const rest = tail ? [tail.before, tail.inside] : [otherwise]
  return `(block $__tests ${resultStr}\n${[...ifs, ...rest].filter((x) => x !== '').join('\n')})`
}

// A local or a constant: free to repeat, and nothing that runs in between
// changes it.
const isSimple = (wat: string) => /^\((local\.get \$[\w-]+|i32\.const -?\d+)\s*\)$/.test(wat)

// Whether an address used `uses` times is written out at each: a local's read
// is, and a constant that takes no more bytes so than in a local, which is
// declared, set by a tee and read in 2 bytes each. One of 64 and up takes more
// than 2 itself.
function isRepeated(ptr: string, uses: number): boolean {
  const constant = i32Constant(ptr)
  if (constant === null) return isSimple(ptr)
  let bytes = 2
  for (let n = constant; n < -64 || n > 63; n >>= 7) bytes++
  return (uses - 1) * (bytes - 2) <= 4
}

// Whether an expression can be evaluated again for the same value and nothing
// else: it makes no calls, sets and stores nothing, and has no control flow.
const EFFECTS = /\((?:call|call_indirect|local\.set|local\.tee|global\.set|memory\.\w+|block|loop|if|br|br_if|br_table|return|unreachable|[if](?:32|64)\.store(?:8|16|32)?)\b/
const isRepeatable = (wat: string) => !EFFECTS.test(wat)

// Whether an expression whose value is not needed can be left out: it has no
// effects and cannot trap. Integer division and remainder trap (by zero, and
// the one quotient that overflows), and so do a float converted to an integer
// that cannot hold it and a load from outside memory.
const TRAPS = /\((?:i(?:32|64)\.(?:div|rem)_[su]|i(?:32|64)\.trunc_f(?:32|64)_[su]|[if](?:32|64)\.load)/
const isDroppable = (wat: string) => isRepeatable(wat) && !TRAPS.test(wat)

// Whether an expression reads linear memory, or a global.
const loadsMemory = (wat: string) => /\([if](?:32|64)\.load/.test(wat)
const readsGlobal = (wat: string) => /\(global\.get\b/.test(wat)

// Whether an expression reads memory, or could through a call.
const readsMemory = (wat: string) => loadsMemory(wat) || /\((?:call|call_indirect)\b/.test(wat)

// Whether an expression writes memory, or could through a call.
const writesMemory = (wat: string) => /\((?:call|call_indirect|memory\.(?:copy|fill)|[if](?:32|64)\.store(?:8|16|32)?)\b/.test(wat)

// Whether `wat` sets a local that `address` reads: an if or a block that is a
// value can assign on its way to it (p.* = if c { p = q ... }), and then the
// address is another one after the value than before it.
function setsLocalOf(wat: string, address: string): boolean {
  for (const [, name] of address.matchAll(/\(local\.get (\$[^\s()]+)/g)) {
    if (assigns(wat, 'local.set', name) || assigns(wat, 'local.tee', name)) return true
  }
  return false
}

// Whether `wat` can change what `read` gives, as far as that is locals and
// globals: by setting one it reads, or, where it reads a global, by a call. It
// asks of the registers a name of the source means, never of the name: two
// names can be one global, imported twice from the module that has it.
function changes(wat: string, read: string): boolean {
  if (setsLocalOf(wat, read)) return true
  if (!readsGlobal(read)) return false
  // (the helper of a wide operation, $__w2_add, sets no global)
  if (/\((?:call_indirect\b|call (?!\$__w\d+_))/.test(wat)) return true
  return [...read.matchAll(/\(global\.get (\$[^\s()]+)/g)].some(([, name]) => assigns(wat, 'global.set', name))
}

function assigns(wat: string, op: 'local.set' | 'local.tee' | 'global.set', name: string): boolean {
  const set = `(${op} ${name}`
  for (let at = wat.indexOf(set); at >= 0; at = wat.indexOf(set, at + 1)) if (/[\s)]/.test(wat[at + set.length] ?? '')) return true
  return false
}

// Whether `second` can be evaluated before `first` for the same values:
// `first` has no effects and cannot trap, and `second` changes nothing that
// it reads. The object of a checked index or a range is evaluated before
// the index (N16, reference 4), and where this holds either way the order
// does not matter.
function commutes(first: string, second: string): boolean {
  return isDroppable(first) && !changes(second, first)
}

// The load and store instructions for one scalar. Integers narrower than a
// word, and bool (one byte), take their own width in memory and an i32 on the
// stack.
function loadOp(type: ResolvedType): string {
  const u = unwrap(type)
  if (u.kind === 'primitive') {
    if (u.name === 'u8' || u.name === 'bool') return 'i32.load8_u'
    if (u.name === 'i8') return 'i32.load8_s'
    if (u.name === 'u16') return 'i32.load16_u'
    if (u.name === 'i16') return 'i32.load16_s'
  }
  return `${typeToWasmSingle(type)}.load`
}

function storeOp(type: ResolvedType): string {
  const u = unwrap(type)
  if (u.kind === 'primitive') {
    if (u.name === 'u8' || u.name === 'i8' || u.name === 'bool') return 'i32.store8'
    if (u.name === 'u16' || u.name === 'i16') return 'i32.store16'
  }
  return `${typeToWasmSingle(type)}.store`
}

const atOffset = (offset: number) => (offset === 0 ? '' : ` offset=${offset}`)

// The scalars a struct, tuple or fixed array is made of in memory, or null for
// a type that is one scalar (or a slice or wide integer, which keep their own
// forms below).
function aggregateParts(type: ResolvedType): RT.MemoryPart[] | null {
  const u = unwrap(type)
  if (u.kind !== 'tuple' && !(u.kind === 'array' && RT.isValueArray(u))) return null
  const parts = RT.memoryParts(u)
  if (!parts) throw new Error(`${RT.typeToString(type)} has no fixed size in memory`)
  return parts
}

// Reads a value of any type from memory at `ptr`, leaving its wasm values on
// the stack in order. A value of several parts (a slice, a wide integer, a
// struct, tuple or fixed array, nested as deep as they go) is one load per
// part, at the part's offset.
//
// The address is evaluated once. A slice or wide integer repeats an address
// that has no effects, as their loads always have. A struct can have many
// parts, so an address that is more than a local or a constant goes into a
// scratch local with the first load.
//
// The value lies at `ptr` plus `offset`, a constant that each load takes as
// its offset= immediate (reference 11.4): p.y of a *Point is
// (f32.load offset=4 p).
function loadFromMemory(type: ResolvedType, ptr: string, ctx: CodegenContext, offset = 0): string {
  // What holds an enum has no one list of parts: which bytes it has
  // depends on its variant.
  if (RT.enumIn(type)) return byteSize(type) === 0 ? unusedAddress(ptr) : loadHolding(type, ptr, ctx, offset)
  const nw = wideIntParts(type)
  const u = unwrap(type)
  if (nw > 0 || u.kind === 'slice') {
    const loads = (p: string) => nw > 0
      ? Array.from({ length: nw }, (_, i) => `(i64.load offset=${offset + i * 8} ${p})`).join(' ')
      // Slice: load ptr + len (two i32s) — same layout as tuple (ptr, len)
      : `(i32.load${atOffset(offset)} ${p}) (i32.load offset=${offset + 4} ${p})`
    if (isRepeatable(ptr)) return loads(ptr)
    const tmp = scratchLocal(ctx, 'i32')
    return `(block (result ${typeToWasm(type).join(' ')}) (local.set ${tmp} ${ptr}) ${loads(`(local.get ${tmp})`)})`
  }
  const parts = aggregateParts(type)
  if (!parts) return `(${loadOp(type)}${atOffset(offset)} ${ptr})`
  if (parts.length === 0) return unusedAddress(ptr)
  let first = ptr
  let rest = ptr
  if (parts.length > 1 && !isRepeated(ptr, parts.length)) {
    const tmp = scratchLocal(ctx, 'i32')
    first = `(local.tee ${tmp} ${ptr})`
    rest = `(local.get ${tmp})`
  }
  return parts.map((p, i) => `(${loadOp(p.type)}${atOffset(offset + p.offset)} ${i === 0 ? first : rest})`).join(' ')
}

// Even a place of zero bytes evaluates its address, before any stored value.
function unusedAddress(ptr: string, value = ''): string {
  return isDroppable(ptr) ? value : `(drop ${ptr}) ${value}`.trimEnd()
}

// Types as wide as an access can be that cover this many bytes: u64s, then
// at most one each of u32, u16 and u8
function wideParts(size: number): ResolvedType {
  const widths = [...Array<64>(Math.floor(size / 8)).fill(64), ...([32, 16, 8] as const).filter((bits) => size & (bits / 8))]
  return RT.tuple(widths.map((bits) => RT.field(null, RT.primitive(`u${bits}`))))
}

// How many of them there are
const wideCount = (size: number) => Math.floor(size / 8) + [4, 2, 1].filter((n) => size & n).length

// A place as an address of its own. It is added as `&` adds it, wrapping,
// where a load or a store takes the offset as its immediate.
function addressOf(place: MemoryPlace): string {
  const base = place.base()
  if (place.offset === 0) return base
  const constant = i32Constant(base)
  return constant === null ? `(i32.add ${base} (i32.const ${place.offset}))` : `(i32.const ${(constant + place.offset) >>> 0})`
}

// The place in memory whose bytes are, as they are, the value an expression
// gives a place of type `type`. Null for a value held in registers, and for
// one that is converted on its way (RT.sameInMemory, which the checker asks too
// when it counts registers: movesBytes).
function copiedFrom(type: ResolvedType, expr: AST.Expr, ctx: CodegenContext): { place: MemoryPlace; source: AST.Expr } | null {
  let source = ungroup(expr)
  while (source.kind === 'AnnotationExpr') source = ungroup(source.expr)
  if (source.kind !== 'MemberExpr' && source.kind !== 'IndexExpr' && source.kind !== 'CoalesceExpr') return null
  // (xs[i] with an index to be tested is an optional, none where it fails)
  if (source.kind === 'IndexExpr' && ctx.unproven.has(source)) return null
  const from = lookupExprType(source, ctx)
  if (!from || !byteSize(type) || !RT.sameInMemory(from, type)) return null
  const place = memoryPlace(source, ctx)
  return place && { place, source }
}

// How many loads a value of a type takes, counted no further than `most`
function partsUpTo(type: ResolvedType, most: number): number {
  const u = unwrap(type)
  if (u.kind === 'slice') return 2
  if (u.kind === 'pointer') return 1
  if (u.kind === 'primitive') return Math.max(1, (byteSize(u) ?? 0) / 8)
  if (u.kind === 'array') {
    const each = partsUpTo(u.element, most)
    return Math.min(most, each * (RT.isValueArray(u) ? u.sizes[0] : 0))
  }
  const fields = u.kind === 'tuple' ? u.fields : u.kind === 'enum' ? u.variants.flatMap((v) => v.fields ?? []) : []
  return Math.min(most, fields.reduce((n, f) => n + partsUpTo(f.type, most), u.kind === 'enum' ? 1 : 0))
}

// A value of several parts read from one place in memory and written to
// another, moved as its bytes (reference 11.4). Null where it isn't (copiedFrom).
function moveInMemory(type: ResolvedType, place: MemoryPlace, expr: AST.Expr, ctx: CodegenContext): string | null {
  if (partsUpTo(type, 2) < 2) return null
  const from = copiedFrom(type, expr, ctx)
  return from && copyBytes(type, place, from, ctx)
}

// The bytes of a value of `type` copied from one place to another: by loads
// and stores as wide as they can be, or by a memory.copy past MOST_MOVED
// where one load and store won't do
function copyBytes(type: ResolvedType, place: MemoryPlace, from: { place: MemoryPlace; source: AST.Expr }, ctx: CodegenContext): string {
  const size = byteSize(type) ?? 0
  if (partsUpTo(type, MOST_MOVED + 1) > MOST_MOVED && wideCount(size) > 1) {
    return `(memory.copy ${addressOf(place)} ${addressOf(from.place)} (i32.const ${size}))`
  }
  const bytes = wideParts(size)
  return storeToMemory(bytes, place.base(), marked(loadFromMemory(bytes, from.place.base(), ctx, from.place.offset), from.source, false), ctx, from.source, place.offset)
}

// A literal of several parts whose bytes are all the same, written to
// memory as moveInMemory writes a value: by stores as wide as they can be, or
// by a memory.fill. Null for any other value.
function fillInMemory(type: ResolvedType, place: MemoryPlace, expr: AST.Expr, ctx: CodegenContext): string | null {
  const parts = partsUpTo(type, MOST_MOVED + 1)
  const size = byteSize(type)
  if (parts < 2 || !size) return null
  const wide = wideCount(size)
  if (parts <= MOST_MOVED && wide >= parts) return null
  const byte = literalByte(expr, type, {
    constants: ctx.constants,
    repeats: (repeat) => repeatCount(repeat, ctx) ?? 0,
    fieldsOf: (call) => {
      const built = ctx.calls.get(call)
      if (built) return built.kind === 'TupleExpr' ? built.elements : null
      return call.callee.kind === 'IdentExpr' && ctx.symbols.get(call.callee.name)?.kind === 'type' ? call.args : null
    },
  })
  if (byte === null) return null
  // (one store of eight bytes takes more than a fill, but for zeros or ones)
  if (parts > MOST_MOVED && !(wide === 1 && (byte === 0 || byte === 255))) {
    return `(memory.fill ${addressOf(place)} (i32.const ${byte}) (i32.const ${size}))`
  }
  const bytes = wideParts(size)
  const value = (aggregateParts(bytes) ?? []).map(({ type }) => {
    const all = BigInt.asIntN((byteSize(type) ?? 0) * 8, 0x0101010101010101n * BigInt(byte))
    return `(${typeToWasmSingle(type)}.const ${all})`
  }).join(' ')
  return storeToMemory(bytes, place.base(), value, ctx, expr, place.offset)
}

// A store takes the low bits itself. A wider destination, though, must
// store the converted value (e.g. a u64 converted to u8 in a u16 field).
function storeExpression(type: ResolvedType, place: MemoryPlace, expr: AST.Expr, ctx: CodegenContext): string {
  const source = ungroup(expr)
  const operand = fromI64(source, ctx)
  if (operand) {
    const narrow = lookupExprType(source, ctx)
    const bits = narrow && RT.intBitWidth(narrow)
    if (bits && bits < 64 && bits === RT.intBitWidth(type)) {
      const value = exprToWat(operand, ctx)
      return `(i64.store${bits}${atOffset(place.offset)} ${place.base()} ${value})`
    }
  }
  const bytes = moveInMemory(type, place, expr, ctx) ?? fillInMemory(type, place, expr, ctx)
  if (bytes) return bytes
  const value = narrowOf(expr, type, ctx).wat
  return storeToMemory(type, place.base(), value, ctx, expr, place.offset)
}

// Writes a value of any type to memory at `ptr`: one store per part, as
// loadFromMemory reads them.
//
// An assignment reads its whole value before it writes any of it. When the
// value is given part by part and a part after the first reads memory, an
// earlier store could change what it reads: the same place rebuilt from its
// own fields (p.* = (p.b, p.a)), or a copy from a place that overlaps this one.
// So then all the parts go on the stack, each above its address, before the
// stores run. A value that arrives on the stack in one piece (a call's result)
// waits in scratch locals; a wide integer has a helper for that.
//
// What a later part writes counts as much as what it reads: a store it makes
// on its way (p.* = Point(1, if c { p.x = 9 ... })) belongs to the value, so it
// comes before every store of the assignment, not between two of them.
//
// The address is evaluated once, as for loads, and before the value: it is the
// place the target named when the assignment began. A local or a constant is
// repeated instead, and a slice or wide integer repeats an address that reads
// no memory, has no effects, and reads no global while the value has effects;
// but only when the value sets no local the address reads.
function storeToMemory(type: ResolvedType, ptr: string, value: string, ctx: CodegenContext, valueExpr?: AST.Expr, base = 0): string {
  if (RT.enumIn(type)) {
    if (byteSize(type) === 0) return unusedAddress(ptr, value)
    return storeHolding(type, ptr, value, valueExpr, ctx, base)
  }
  const nw = wideIntParts(type)
  const u = unwrap(type)
  const parts = nw > 0 || u.kind === 'slice' ? RT.memoryParts(u) : aggregateParts(type)
  if (!parts) return `(${storeOp(type)}${atOffset(base)} ${ptr} ${value})`
  if (parts.length === 0) return unusedAddress(ptr, value)
  if (parts.length === 1) return `(${storeOp(parts[0].type)}${atOffset(base + parts[0].offset)} ${ptr} ${value})`

  const values = trySplitMultiValue(value, parts.length)
  // The helper stores at the address it is given. A field at an offset is
  // stored limb by limb from scratch locals below instead, each store taking
  // the offset as its immediate, so that an address past the end of memory
  // traps as any field's does, where an add before the call would wrap.
  if (nw > 0 && !values && base === 0) return `(call ${wideHelperName(nw, 'store')} ${ptr} ${value})`

  const repeat = (isRepeated(ptr, parts.length) ||
    ((nw > 0 || u.kind === 'slice') && isRepeatable(ptr) && !loadsMemory(ptr) && !(readsGlobal(ptr) && !isRepeatable(value)))) &&
    !setsLocalOf(value, ptr)
  let first = ptr
  let rest = ptr
  if (!repeat) {
    const tmp = scratchLocal(ctx, 'i32')
    first = `(local.tee ${tmp} ${ptr})`
    rest = `(local.get ${tmp})`
  }
  const at = (i: number) => (i === 0 ? first : rest)
  // Wide integers have always spelled out the first limb's offset.
  const offset = (i: number) => (nw > 0 ? ` offset=${base + parts[i].offset}` : atOffset(base + parts[i].offset))
  const store = (i: number, operands: string) => `(${storeOp(parts[i].type)}${offset(i)}${operands})`

  if (values) {
    if (!values.slice(1).some((v) => readsMemory(v) || writesMemory(v))) {
      return parts.map((_, i) => {
        const [op, v] = narrowStore(storeOp(parts[i].type), values[i])
        return `(${op}${offset(i)} ${at(i)} ${v})`
      }).join('\n')
    }
    return [
      ...parts.map((_, i) => `${at(i)} ${values[i]}`),
      ...parts.map((_, i) => store(i, '')).reverse(),
    ].join('\n')
  }
  // The first part can be stored straight off the stack once the others are
  // out of its way.
  const temps = parts.slice(1).map((p) => scratchLocal(ctx, typeToWasmSingle(p.type)))
  return [
    first,
    value,
    ...[...temps].reverse().map((t) => `(local.set ${t})`),
    store(0, ''),
    ...temps.map((t, i) => store(i + 1, ` ${rest} (local.get ${t})`)),
  ].join('\n')
}

// === Enums in memory ===

// An address that is used `uses` times: one that is repeated as it is,
// anything else evaluated once, into a scratch local at its first use
// (the first one evaluated, where the uses are written in the order they run).
function addressOnce(ptr: string, uses: number, ctx: CodegenContext): () => string {
  if (isRepeated(ptr, uses)) return () => ptr
  const tmp = scratchLocal(ctx, 'i32')
  let used = false
  return () => {
    if (used) return `(local.get ${tmp})`
    used = true
    return `(local.tee ${tmp} ${ptr})`
  }
}

// How many times the code that reads or writes a value holding an enum names
// its address: at each enum's tag, and at each scalar of every variant
function addressUses(type: ResolvedType): number {
  const u = unwrap(type)
  const all = (fields: ResolvedField[]) => fields.reduce((n, f) => n + addressUses(f.type), 0)
  if (u.kind === 'enum') return 1 + u.variants.reduce((n, v) => n + all(v.fields ?? []), 0)
  if (u.kind === 'tuple') return all(u.fields)
  if (u.kind === 'array' && RT.isValueArray(u)) return (u.sizes?.[0] as number) * addressUses(u.element)
  return RT.memoryParts(u)?.length ?? 0
}

// Reads a value that holds an enum, at any depth, from memory (reference
// 2.9): part by part, in field order, an enum part by its tag and then the
// fields of the variant the tag names. The address is evaluated once.
function loadHolding(type: ResolvedType, ptr: string, ctx: CodegenContext, offset = 0): string {
  return loadAt(type, addressOnce(ptr, addressUses(type), ctx), offset, ctx)
}

function loadAt(type: ResolvedType, addr: () => string, offset: number, ctx: CodegenContext): string {
  const u = unwrap(type)
  if (u.kind === 'enum') return loadEnumAt(u, addr, offset, ctx)
  if (u.kind === 'tuple') {
    const offsets = fieldOffsets(u)
    return u.fields.map((f, i) => loadAt(f.type, addr, offset + offsets[i], ctx)).join(' ')
  }
  if (u.kind === 'array' && RT.isValueArray(u)) {
    const stride = byteSize(u.element) ?? 0
    return Array.from({ length: u.sizes?.[0] as number }, (_, i) => loadAt(u.element, addr, offset + i * stride, ctx)).join(' ')
  }
  const parts = RT.memoryParts(u)
  if (!parts) throw new Error(`${RT.typeToString(type)} has no fixed size in memory`)
  return parts.map((p) => `(${loadOp(p.type)}${atOffset(offset + p.offset)} ${addr()})`).join(' ')
}

// Where each field of a struct lies in memory, from the struct's start
function fieldOffsets(u: RT.TupleRT): number[] {
  const layout = layoutOf(u)
  if (!layout) throw new Error(`${RT.typeToString(u)} has no fixed size in memory`)
  return layout.offsets
}

// A struct's layout, worked out once for each struct
const layouts = new WeakMap<RT.TupleRT, RT.StructLayout | null>()

function layoutOf(u: RT.TupleRT): RT.StructLayout | null {
  let layout = layouts.get(u)
  if (layout === undefined) {
    layout = RT.structLayout(u)
    layouts.set(u, layout)
  }
  return layout
}

// Where a field, by its name or its place, lies in memory from the start of
// what has it
function fieldOffset(t: ResolvedType, field: string | number): number | null {
  const u = unwrap(t)
  if (u.kind !== 'tuple') return RT.fieldByteOffset(u, field)
  return layoutOf(u)?.offsets[typeof field === 'number' ? field : RT.fieldIndex(u.fields, field)] ?? null
}

// An enum in memory: its tag's load, then one if for each payload variant in
// declaration order, each nested in the else of the one before (flat for
// many, testChain), whose result is the slots: that variant's fields, each
// put in its slot, then zeros. The innermost else, for a unit variant or a
// tag no variant has, gives zeros.
function loadEnumAt(e: RT.EnumRT, addr: () => string, offset: number, ctx: CodegenContext): string {
  const layout = RT.enumLayout(e)
  if (!layout) throw new Error(`${RT.typeToString(e)} has no fixed size in memory`)
  const tagLoad = `(${loadOp(layout.tag)}${atOffset(offset)} ${addr()})`
  const slots = RT.enumSlots(e)
  if (slots.length === 0) return tagLoad
  const tag = scratchLocal(ctx, 'i32')
  const result = `(result ${slots.join(' ')})`
  const branches: [number, string][] = []
  e.variants.forEach((v, k) => {
    if (!v.fields || v.fields.length === 0) return
    const values: string[] = []
    let at = 0
    let fieldOffset = offset + layout.tagBytes
    for (const f of v.fields) {
      const from = typeToWasm(f.type)
      if (from.length > 0) values.push(intoSlots(loadAt(f.type, addr, fieldOffset, ctx), from, slots.slice(at, at + from.length), ctx))
      at += from.length
      fieldOffset += byteSize(f.type) ?? 0
    }
    for (const slot of slots.slice(at)) values.push(zeroOf(slot))
    branches.push([k, values.join(' ')])
  })
  const tests = branches.map(([k, values]): [string, string] => [tagIs(`(local.get ${tag})`, k, e.variants.length), values])
  const chain = testChain(tests, slots.map(zeroOf).join(' '), result, (test, then, rest) => `(if ${result} ${test}\n(then ${then})\n(else ${rest}))`, ctx)
  return `(local.tee ${tag} ${tagLoad})\n${chain}`
}

// A part of a value as it lies in memory: where it starts, the scalar it is
// stored as, and its value
type StoredPart = { offset: number; type: RT.PrimitiveRT | RT.PointerRT; value: string }

// A value that holds an enum, written into memory (reference 2.9). A value
// written there as variants (Grey(k), Pixel(Grey(k), 9), (Red, 0)) is a struct
// of fixed parts, its tags constants among them, and is stored as such a
// struct is. Any other value is computed whole, its registers kept in scratch
// locals unless they are a variable's (or constants), and its parts stored
// in field order, an enum part by its tag and then one if for each payload
// variant (nested, or flat for many: testChain), which stores that variant's
// fields from its slots. The padding of an enum is never written. The
// address is computed first.
function storeHolding(type: ResolvedType, ptr: string, value: string, valueExpr: AST.Expr | undefined, ctx: CodegenContext, offset = 0): string {
  const fixed = valueExpr ? fixedParts(type, valueExpr, offset, ctx) : null
  if (fixed) return storeParts(fixed, ptr, ctx)
  const [setup, regs] = registersHeld(value, typeToWasm(type), ctx)
  let pre = ''
  let base = ptr
  if (!isRepeated(ptr, addressUses(type)) || setsLocalOf(value, ptr)) {
    const tmp = scratchLocal(ctx, 'i32')
    pre = `(local.set ${tmp} ${ptr})`
    base = `(local.get ${tmp})`
  }
  const stores = storeRegsAt(type, base, offset, regs, { next: 0 }, ctx)
  return [pre, setup, stores].filter((x) => x !== '').join('\n')
}

// The registers of a value, each as an expression that can be read more than
// once: a variable's reads or constants as they are, anything else into
// scratch locals, last register first. Gives what sets them, and them.
function registersHeld(value: string, wasm: string[], ctx: CodegenContext): [string, string[]] {
  const parts = trySplitMultiValue(value, wasm.length)
  if (parts && parts.every((p) => /^\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)$/.test(p))) return ['', parts]
  const temps = wasm.map((w) => scratchLocal(ctx, w))
  return [[value, ...[...temps].reverse().map((t) => `(local.set ${t})`)].join('\n'), temps.map((t) => `(local.get ${t})`)]
}

// Stores registers `regs` (from `cursor.next` on) of a value of `type` at
// `base` + `offset`, part by part in field order
function storeRegsAt(type: ResolvedType, base: string, offset: number, regs: string[], cursor: { next: number }, ctx: CodegenContext): string {
  const u = unwrap(type)
  if (u.kind === 'enum') {
    const layout = RT.enumLayout(u)
    if (!layout) throw new Error(`${RT.typeToString(type)} has no fixed size in memory`)
    const slots = RT.enumSlots(u)
    const tag = regs[cursor.next++]
    const slotRegs = regs.slice(cursor.next, cursor.next + slots.length)
    cursor.next += slots.length
    // A tag is stored in its width.
    const out = [`(${storeOp(layout.tag)}${atOffset(offset)} ${base} ${tag})`]
    const branches: [number, string][] = []
    u.variants.forEach((v, k) => {
      if (!v.fields || v.fields.length === 0) return
      const stores: string[] = []
      let at = 0
      let fieldOffset = offset + layout.tagBytes
      for (const f of v.fields) {
        const from = typeToWasm(f.type)
        const values = from.map((w, i) => toSlot(slotRegs[at + i], w, slots[at + i], 'out'))
        stores.push(storeRegsAt(f.type, base, fieldOffset, values, { next: 0 }, ctx))
        at += from.length
        fieldOffset += byteSize(f.type) ?? 0
      }
      branches.push([k, stores.filter((x) => x !== '').join(' ')])
    })
    const tests = branches.map(([k, stores]): [string, string] => [tagIs(tag, k, u.variants.length), stores])
    const chain = testChain(tests, '', '', (test, then, rest) => `(if ${test}\n(then ${then})${rest ? `\n(else ${rest})` : ''})`, ctx)
    if (chain) out.push(chain)
    return out.join('\n')
  }
  if (u.kind === 'tuple') {
    const offsets = fieldOffsets(u)
    return u.fields.map((f, i) => storeRegsAt(f.type, base, offset + offsets[i], regs, cursor, ctx)).filter((x) => x !== '').join('\n')
  }
  if (u.kind === 'array' && RT.isValueArray(u)) {
    const stride = byteSize(u.element) ?? 0
    return Array.from({ length: u.sizes?.[0] as number }, (_, i) => storeRegsAt(u.element, base, offset + i * stride, regs, cursor, ctx)).filter((x) => x !== '').join('\n')
  }
  const parts = RT.memoryParts(u)
  if (!parts) throw new Error(`${RT.typeToString(type)} has no fixed size in memory`)
  return parts.map((p) => `(${storeOp(p.type)}${atOffset(offset + p.offset)} ${base} ${regs[cursor.next++]})`).join(' ')
}

const ZERO = /^\((i32|i64|f32|f64)\.const (0|0x0|-?0\.0+|0e0)\)$/

// The parts a value written as variants is stored as, at `offset`: the tag
// constant and the fields of each variant written there, and the parts of
// every other field. Null where an enum part of it is no variant written
// there, or where a part's value is not written as its parts.
function fixedParts(type: ResolvedType, expr: AST.Expr, offset: number, ctx: CodegenContext): StoredPart[] | null {
  const value = ungroup(expr)
  const u = unwrap(type)
  if (!RT.enumIn(u)) {
    const parts = RT.memoryParts(u)
    if (!parts) return null
    // The written expression, not its ungrouped value: the conversion the
    // checker recorded is on the outer node, `(x)` in `B((x))`.
    const wat = exprToWat(expr, ctx)
    const values = parts.length === 1 ? [wat] : trySplitMultiValue(wat, parts.length)
    if (!values) return null
    return parts.map((p, i) => ({ offset: offset + p.offset, type: p.type, value: values[i] }))
  }
  if (u.kind === 'enum') {
    const k = ctx.variants?.get(value)
    if (k === undefined) return null
    const layout = RT.enumLayout(u)
    if (!layout) return null
    const parts: StoredPart[] = [{ offset, type: layout.tag, value: `(i32.const ${k})` }]
    const fields = u.variants[k].fields ?? []
    const payload = value.kind === 'CallExpr' ? ctx.payloads?.get(value) : undefined
    if (fields.length > 0) {
      if (!payload || ctx.fieldOrder.has(payload)) return null
      let at = offset + layout.tagBytes
      for (const [j, f] of fields.entries()) {
        const v = argValue(payload.elements[j])
        const inner = v && fixedParts(f.type, v, at, ctx)
        if (!inner) return null
        parts.push(...inner)
        at += byteSize(f.type) ?? 0
      }
    }
    return parts
  }
  if (u.kind === 'tuple') {
    // A tuple literal, or a struct's constructor: the tuple of its arguments
    const lowered = value.kind === 'CallExpr' ? ctx.calls.get(value) : undefined
    const constructed = value.kind === 'CallExpr' && !lowered && value.callee.kind === 'IdentExpr' && ctx.symbols.get(value.callee.name)?.kind === 'type'
      ? { kind: 'TupleExpr' as const, elements: value.args, span: value.span }
      : null
    const tuple = value.kind === 'TupleExpr' ? value : lowered?.kind === 'TupleExpr' ? lowered : constructed
    if (!tuple || ctx.fieldOrder.has(tuple) || tuple.elements.length !== u.fields.length || tuple.elements.some((e) => e.name !== null)) return null
    const parts: StoredPart[] = []
    const offsets = fieldOffsets(u)
    for (const [j, f] of u.fields.entries()) {
      const v = argValue(tuple.elements[j])
      const inner = v && fixedParts(f.type, v, offset + offsets[j], ctx)
      if (!inner) return null
      parts.push(...inner)
    }
    return parts
  }
  return null
}

// Stores parts of fixed offsets, as a struct's are stored: one after
// another, or, where a part after the first reads or writes memory, all of
// them on the stack, each above its address, before the stores run.
function storeParts(parts: StoredPart[], ptr: string, ctx: CodegenContext): string {
  const repeat = isRepeated(ptr, parts.length) && !parts.some((p) => setsLocalOf(p.value, ptr))
  let first = ptr
  let rest = ptr
  if (!repeat) {
    const tmp = scratchLocal(ctx, 'i32')
    first = `(local.tee ${tmp} ${ptr})`
    rest = `(local.get ${tmp})`
  }
  const at = (i: number) => (i === 0 ? first : rest)
  const store = (i: number, operands: string) => `(${storeOp(parts[i].type)}${atOffset(parts[i].offset)}${operands})`
  if (!parts.slice(1).some((p) => readsMemory(p.value) || writesMemory(p.value))) {
    return parts.map((p, i) => store(i, ` ${at(i)} ${p.value}`)).join('\n')
  }
  return [...parts.map((p, i) => `${at(i)} ${p.value}`), ...parts.map((_, i) => store(i, '')).reverse()].join('\n')
}

// The values of a multi-value expression's text, one to a part, where its
// parts are its values: every top-level part is one instruction that leaves
// exactly one value (oneValue). Otherwise this throws, and the caller takes
// the values from the stack, which is right for any text of n values. The
// count of parts alone says nothing: a call that gives two values beside a
// call that gives none is two parts and two values, the wrong ones.
function splitMultiValue(wat: string, n: number): string[] {
  if (n === 1) return [wat]
  const parts: string[] = []
  let depth = 0
  let start = -1
  for (let i = 0; i < wat.length; i++) {
    if (wat[i] === '(') {
      if (depth === 0) start = i
      depth++
    } else if (wat[i] === ')') {
      depth--
      if (depth === 0 && start >= 0) {
        parts.push(wat.slice(start, i + 1))
        start = -1
      }
    }
  }
  if (parts.length === n && parts.every(oneValue)) return parts
  throw new Error(`Expected ${n} values, one to a part, got ${parts.length} parts: ${wat.slice(0, 80)}...`)
}

// How many values each function called gives, by its wasm name: set where a
// call is written (callWat), so the text of a call says what it leaves.
const callResults = new Map<string, number>()

function callWat(name: string, operands: string, results: number | undefined): string {
  if (results === undefined) callResults.delete(name)
  else callResults.set(name, results)
  return `(call $${name}${operands ? ` ${operands}` : ''})`
}

// Whether a folded instruction leaves exactly one value, taking nothing from
// the stack but its operands: a constant or a read; an operator on its
// operands; a block, loop or if of one result; a call of a function that
// gives one value. Anything else (a statement, a call that gives no value or
// several, a block of several results, an instruction this does not know)
// is not known to, and is never taken for a value.
const LEAF_VALUE = /^\((?:(?:[if](?:32|64)\.const|local\.get|global\.get|ref\.func)\s+[^\s()]+|memory\.size)\s*\)$/
const OPERATOR = /^\((?:local\.tee\s+[^\s()]+|select|memory\.grow|[if](?:32|64)\.(?!store|const)[a-z0-9_]+(?:\s+(?:offset|align)=\d+)*)\s*\(/
const ONE_RESULT = /^\((?:block|loop|if)(?:\s+\$[^\s()]+)?\s+\(result\s+[a-z0-9]+\s*\)/
const CALL = /^\(call\s+\$([^\s()]+)/
function oneValue(part: string): boolean {
  if (LEAF_VALUE.test(part) || OPERATOR.test(part) || ONE_RESULT.test(part)) return true
  const call = CALL.exec(part)
  return call !== null && callResults.get(call[1]) === 1
}

// The type the checker recorded for an expression.
function lookupExprType(expr: AST.Expr, ctx: CodegenContext): ResolvedType | undefined {
  const type = ctx.exprTypes.get(expr)
  return type && unwrap(type)
}

function widenToWide(wat: string, fromType: ResolvedType | undefined, toParts: number): string {
  const fromParts = fromType ? wideIntParts(fromType) : 0
  if (fromParts >= toParts) return wat
  if (fromParts === 0) {
    const fromWt = fromType ? typeToWasmSingle(fromType) : 'i32'
    const first = fromWt === 'i64' ? wat : `(i64.extend_i32_u ${wat})`
    const zeros = Array(toParts - 1).fill('(i64.const 0)').join(' ')
    return `${first} ${zeros}`
  }
  // The value's limbs, as they are, then the limbs above them
  return [wat, ...Array(toParts - fromParts).fill('(i64.const 0)')].join(' ')
}

// The type of the value exprToWat leaves on the stack: the expression's own,
// or the one the checker widens it to where it's used.
function valueType(expr: AST.Expr, ctx: CodegenContext): ResolvedType | undefined {
  return ctx.coercions.get(expr) ?? cellOf(expr, ctx) ?? lookupExprType(expr, ctx)
}

// The pointer a `mut` literal laid out in a cell is, in parentheses or with
// a type written too (see TypeCheckResult.cells): its code is one address,
// whatever the literal's own type is.
function cellOf(expr: AST.Expr, ctx: CodegenContext): RT.PointerRT | undefined {
  for (let e = expr; ; ) {
    const cell = ctx.cells?.get(e)
    if (cell) return cell
    const inner = e.kind === 'AnnotationExpr' ? e.expr : ungroup(e)
    if (inner === e) return undefined
    e = inner
  }
}

const COMPARISON_OPS: ReadonlySet<string> = new Set(['==', '!=', '<', '>', '<=', '>='])
const SHIFT_OPS: ReadonlySet<string> = new Set(['<<', '>>', '<<<', '>>>'])

// The wasm instruction for a binary operator on operands of one type, each a
// single wasm value.
function binaryInstruction(op: string, type: ResolvedType): string {
  const wt = typeToWasmSingle(type)
  const float = isFloat(type)
  const sign = isSigned(type) ? 's' : 'u'
  switch (op) {
    case '+': return `${wt}.add`
    case '-': return `${wt}.sub`
    case '*': return `${wt}.mul`
    case '/': return float ? `${wt}.div` : `${wt}.div_${sign}`
    case '%': return `${wt}.rem_${sign}`
    case '==': return `${wt}.eq`
    case '!=': return `${wt}.ne`
    case '<': return float ? `${wt}.lt` : `${wt}.lt_${sign}`
    case '>': return float ? `${wt}.gt` : `${wt}.gt_${sign}`
    case '<=': return float ? `${wt}.le` : `${wt}.le_${sign}`
    case '>=': return float ? `${wt}.ge` : `${wt}.ge_${sign}`
    case '&': return `${wt}.and`
    case '|': return `${wt}.or`
    case '^': return `${wt}.xor`
    case '<<': return `${wt}.shl`
    case '>>': return `${wt}.shr_${sign}`
    case '<<<': return `${wt}.rotl`
    case '>>>': return `${wt}.rotr`
    default: throw new Error(`Unknown binary operator: ${op}`)
  }
}

// `left op right` on operands of one type that is a single wasm value, each
// normalized. An 8- or 16-bit result is normalized where it may not be: a
// comparison's is 0 or 1, and a quotient, a remainder or a right shift of
// normalized operands is in the type's range, but for the quotient of the
// most negative value by -1.
function scalarBinaryToWat(op: string, type: ResolvedType, left: string, right: string): string {
  return settle(scalarBinary(op, type, left, right), type)
}

function scalarBinary(op: string, type: ResolvedType, left: string, right: string, rightClean = true): Narrow {
  // A many-pointer moves by elements (4.6): p + n is n elements on
  if ((op === '+' || op === '-') && unwrap(type).kind === 'pointer') right = elementsToBytes(right, type)
  const bits = (primitiveByteSize(type) ?? 4) * 8
  if (bits < 32 && (op === '<<<' || op === '>>>')) {
    // An i32 rotation would take a u8 or u16 through the unused high bits.
    // Repeated across the word, each copy rotates in place.
    const value = isSigned(type) ? `(i32.and ${left} (i32.const ${bits === 8 ? 255 : 65535}))` : left
    left = `(i32.mul ${value} (i32.const ${bits === 8 ? 0x01010101 : 0x00010001}))`
  }
  const inRange = COMPARISON_OPS.has(op) || op === '%' || op === '>>' || (op === '/' && !isSigned(type)) ||
    bitwiseClean(op, type, { wat: left, clean: true }, { wat: right, clean: rightClean })
  return { wat: `(${binaryInstruction(op, type)} ${left} ${right})`, clean: inRange }
}

// The bytes a count of elements of a many-pointer spans: n * sizeof(T),
// folded where n is a constant
function elementsToBytes(count: string, type: ResolvedType): string {
  const element = RT.pointeeArray(type)?.element
  const size = element ? byteSize(element) : null
  if (size === null) throw new Error(`a many-pointer of elements of no known size is moved: ${RT.typeToString(type)}`)
  if (size === 1) return count
  const constant = i32Constant(count)
  if (constant !== null) return `(i32.const ${Math.imul(constant, size)})`
  return `(i32.mul ${count} (i32.const ${size}))`
}

function i32Constant(wat: string): number | null {
  const constant = /^\(i32\.const (-?\d+)\)$/.exec(wat)
  return constant && Number(constant[1]) | 0
}

// A shift or rotate count can be any integer type; wasm wants it in the
// value's. Only the count's low bits matter, so widening or wrapping is exact.
function shiftCountToWat(count: string, countType: ResolvedType | undefined, type: ResolvedType): string {
  if (!countType) return count
  const parts = wideIntParts(type)
  // An i32 constant can supply the low bits directly.
  if ((parts || typeToWasmSingle(type) === 'i64') && /^\(i32\.const \d+\)$/.test(count)) {
    count = count.replace('i32', 'i64')
    countType = RT.primitive('i64')
  }
  const countParts = wideIntParts(countType)
  if (parts > 0) return countParts > parts ? emitConversion(count, countType, type) : widenToWide(count, countType, parts)
  const wt = typeToWasmSingle(type)
  if (countParts > 0) return emitConversion(count, countType, RT.primitive(wt === 'i64' ? 'u64' : 'u32'))
  return coerceWasmType(count, typeToWasmSingle(countType), wt, isSigned(countType))
}

function binaryToWat(expr: AST.BinaryExpr, ctx: CodegenContext): string {
  // Arithmetic on narrow integers is normalized once, at the end.
  const low = lowBitsBinary(expr, ctx)
  if (low) return settle(low, lookupExprType(expr, ctx)!)
  const op = expr.op

  // x == none: whether an optional holds no value
  const noneLeft = isNoneLiteral(expr.left)
  if ((op === '==' || op === '!=') && (noneLeft || isNoneLiteral(expr.right))) {
    const value = noneLeft ? expr.right : expr.left
    const type = valueType(value, ctx)
    if (!type) throw new Error(`Missing type for a comparison with none at offset ${expr.span.start}`)
    if (!RT.isOptional(type)) {
      const effects = discardedExprToWat(value, ctx)
      const answer = `(i32.const ${op === '!=' ? 1 : 0})`
      return effects ? `${effects}\n${answer}` : answer
    }
    const range = testedRange(value, ctx)
    const element = range ? null : testedAddress(value, ctx)
    if (!range && !element && op === '==') return `(i32.eqz ${optionalAddress(type, exprToWat(value, ctx))})`
    const present = range ? [...range.setup, range.fits].join('\n') : element ? `${element.setup}${element.fits}` : presentToWat(type, exprToWat(value, ctx))
    return op === '!=' ? present : `(i32.eqz ${present})`
  }
  const left = exprToWat(expr.left, ctx)
  const shifted = SHIFT_OPS.has(op) ? lookupExprType(expr, ctx) : undefined
  let right = shifted
    ? countToWat(expr.right, shifted, isExactShift(expr, ctx.types), ctx)
    : exprToWat(expr.right, ctx)

  // Logical (short-circuit)
  if (op === '&&') return `(if (result i32) ${left} (then ${right}) (else (i32.const 0)))`
  if (op === '||') return `(if (result i32) ${left} (then (i32.const 1)) (else ${right}))`

  // Two slices, by their address and length, are equal where both words
  // are; where either is optional, as optionals: two nones are equal,
  // whatever their lengths, in either order
  const pairType = valueType(expr.left, ctx)
  if ((op === '==' || op === '!=') && pairType && typeToWasm(pairType).length === 2 && wideIntParts(pairType) === 0) {
    const optional = [expr.left, expr.right].some((side) => {
      const type = valueType(side, ctx)
      return !!type && RT.isOptional(type)
    })
    const equal = pairEqualToWat(left, right, ctx, optional)
    return op === '==' ? equal : `(i32.eqz ${equal})`
  }

  // Get result type from checker
  const resultType = lookupExprType(expr, ctx)
  if (!resultType) {
    throw new Error(`Missing type for binary expression at offset ${expr.span.start}`)
  }

  // The checker brought both operands to one type, the one the operation is
  // done in: the result's, or for a comparison (whose result is bool) the
  // operands'. A shift's count is the exception.
  let operandType = COMPARISON_OPS.has(op) ? valueType(expr.left, ctx) ?? resultType : resultType
  // Unwrap 1-element tuple from parenthesized expressions
  if (operandType.kind === 'tuple' && operandType.fields.length === 1) {
    operandType = operandType.fields[0].type
  }
  // Literal shifts are exact. Wasm masks the count, so split an
  // oversized right shift into width - 1 and one more sign/zero fill.
  // The left operand and the count each run once, in source order.
  if (isExactShift(expr, ctx.types)) {
    const width = Math.max(4, byteSize(operandType) ?? 4) * 8
    const tmp = scratchLocal(ctx, 'i32')
    const count = `(local.get ${tmp})`
    const extra = `(i32.ge_u ${count} (i32.const ${width}))`
    const first = `(select (i32.const ${width - 1}) (local.tee ${tmp} ${right}) ${extra})`
    const parts = wideIntParts(operandType)
    const shift = (value: string, n: string) => {
      const amount = shiftCountToWat(n, RT.primitive('i32'), operandType)
      return parts ? wideCall(parts, wideBinaryOp(op, operandType), value, amount) : scalarBinaryToWat(op, operandType, value, amount)
    }
    return shift(shift(left, first), extra)
  }
  if (SHIFT_OPS.has(op)) right = shiftCountToWat(right, valueType(expr.right, ctx), operandType)

  const nWide = wideIntParts(operandType)
  if (nWide > 1) {
    // Bitwise ops and equality need no carries: do them inline, limb by limb,
    // when both operands split into parts (the hot path in crypto code).
    const limbwise = INLINE_WIDE_OPS[op]
    const lp = limbwise ? trySplitMultiValue(left, nWide) : null
    const rp = lp ? trySplitMultiValue(right, nWide) : null
    if (limbwise && lp && rp) return limbwise(lp, rp)
    return wideCall(nWide, wideBinaryOp(op, operandType), left, right)
  }
  return scalarBinaryToWat(op, operandType, left, right)
}

function unaryToWat(expr: AST.UnaryExpr, ctx: CodegenContext): string {
  // Generated where it is used: a literal laid out in a cell stores only its
  // run-time parts, which the whole operand would generate again.
  let generated: string | undefined
  const operand = (): string => {
    if (generated === undefined) generated = exprToWat(expr.operand, ctx)
    return generated
  }

  // Get type from checker - must be recorded
  const type = lookupExprType(expr, ctx)
  if (!type) {
    throw new Error(`Missing type for unary expression at offset ${expr.span.start}`)
  }
  const wt = typeToWasmSingle(type)

  switch (expr.op) {
    case '-': {
      // Negate: 0 - x for integers, neg for floats
      if (isFloat(type)) {
        return `(${wt}.neg ${operand()})`
      }
      const nw = wideIntParts(type)
      if (nw > 1) return wideCall(nw, 'neg', operand())
      const low = lowBitsUnary(expr, type, ctx)
      if (low) return settle(low, type)
      return `(${wt}.sub (${wt}.const 0) ${operand()})`
    }

    case '~': {
      // Bitwise NOT
      const nw = wideIntParts(type)
      if (nw > 1) {
        const parts = trySplitMultiValue(operand(), nw)
        return parts ? parts.map(p => `(i64.xor ${p} (i64.const -1))`).join(' ') : wideCall(nw, 'not', operand())
      }
      const low = lowBitsUnary(expr, type, ctx)
      if (low) return settle(low, type)
      return `(${wt}.xor ${operand()} (${wt}.const -1))`
    }

    case '!':
      // Logical NOT: x == 0
      return `(i32.eqz ${operand()})`

    case '&': {
      if (expr.operand.kind === 'IndexExpr') {
        const addr = addressOfIndexToWat(expr, expr.operand, ctx)
        if (addr) return addr
      }
      // A place in memory is its address (the operand is addressed, so its
      // code is that address), and a string literal is its own: the checker
      // refuses & before any other pointer.
      // (A literal that fills a cell of an address has the cell's address,
      // not its own: `&"ab"` for a *[]u8.)
      const innerType = lookupExprType(expr.operand, ctx)
      const cell = lookupExprType(expr, ctx)
      const held = cell?.kind === 'pointer' ? unwrap(cell.pointee).kind : null
      const filled = !ctx.addressed.has(expr.operand) && (held === 'pointer' || held === 'slice')
      if (innerType && (innerType.kind === 'pointer' || innerType.kind === 'slice') && !filled) {
        return operand()
      }
      // Anonymous data allocation: look up data section ref
      const innerExpr = addressedLiteral(expr.operand)
      const ref = ctx.literalRefs.get(innerExpr.span.start)
      // A tuple with a value only known when the program runs: its cell is
      // given its values there, computed in the order they are written (an
      // array's are stored by arrayToWat).
      if (ref && cell?.kind === 'pointer' && innerExpr.kind !== 'ArrayExpr' && innerExpr.kind !== 'RepeatExpr' &&
          isRuntimeExpr(innerExpr, ctx)) {
        const stores = cellStores(innerExpr, cell.pointee, ref.ptr, ctx) ?? storeToMemory(cell.pointee, `(i32.const ${ref.ptr})`, operand(), ctx)
        return `${stores}\n(i32.const ${ref.ptr})`
      }
      if (ref) {
        return `(i32.const ${ref.ptr})`
      }
      return operand()
    }

    default:
      throw new Error(`Unknown unary operator: ${expr.op}`)
  }
}

// The stores of a tuple or struct literal's parts known only at run time,
// into its cell at `at`, in the order they are written: its constant parts
// were laid out there when the module was built, as an array literal's are
// (1.5, #103). A constructor (`Count(x, 0)`, `Vec(T)(p, 0, n)`) and a typed
// literal are the tuple of their fields, and an array written out in place
// stores its run-time elements alone. Null for any other value, which is
// stored whole.
function cellStores(expr: AST.Expr, type: ResolvedType, at: number, ctx: CodegenContext): string | null {
  let literal = ungroup(expr)
  while (literal.kind === 'AnnotationExpr') literal = ungroup(literal.expr)
  const u = unwrap(type)
  // An enum is stored whole, its tag and payload together; a struct that
  // holds one stores its other run-time fields alone all the same.
  if (u.kind === 'enum') return null
  if (literal.kind === 'CallExpr') {
    const built = ctx.calls.get(literal)
    if (built?.kind === 'TupleExpr') literal = built
    else if (!built && literal.callee.kind === 'IdentExpr' && /^[A-Z]/.test(literal.callee.name)) {
      literal = { kind: 'TupleExpr', elements: literal.args, span: literal.span }
    }
  }
  if ((literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr') && u.kind === 'array' && RT.isValueArray(u)) {
    const size = byteSize(u.element)
    if (size === null) return null
    const stores: string[] = []
    // A repeat's value is each element in turn, evaluated for each (1.4)
    const repeated = literal.kind === 'RepeatExpr' ? literal.value : null
    const elements = literal.kind === 'ArrayExpr' ? literal.elements : Array.from({ length: u.sizes?.[0] as number }, () => repeated as AST.Expr)
    for (const [k, element] of elements.entries()) {
      if (!isRuntimeField(element, ctx)) continue
      const place = at + k * size
      stores.push(repeated ? repeatedly(ctx, () => partStores(element, u.element, place, ctx)) : partStores(element, u.element, place, ctx))
    }
    return stores.join('\n')
  }
  if (literal.kind !== 'TupleExpr' || u.kind !== 'tuple') return null
  const offsets = RT.structLayout(u)?.offsets
  if (!offsets) return null
  const stores: string[] = []
  for (const [k, element] of literal.elements.entries()) {
    const value = argValue(element)
    if (!value || !isRuntimeField(value, ctx)) continue
    const i = element.name ? RT.fieldIndex(u.fields, element.name) : k
    if (i < 0) return null
    const field = u.fields[i].type
    stores.push(partStores(value, field, at + offsets[i], ctx))
  }
  return stores.join('\n')
}

// The stores of a part of a cell known only at run time, at `place`. A
// literal laid out in a cell of its own where a pointer or a slice is wanted
// (`p: mut [x, 0]`, `&(x, 1)`) has its own run-time parts stored, and its
// address, which is constant, is where the module laid the cell out: it is
// not stored again, so `c.p = other` stays.
function partStores(value: AST.Expr, type: ResolvedType, place: number, ctx: CodegenContext): string {
  const nested = cellStores(value, type, place, ctx)
  if (nested !== null) return nested
  const held = unwrap(type)
  if ((held.kind === 'pointer' || held.kind === 'slice') && laidOutLiteral(value, type, ctx)) {
    // Each value it gives is dropped: a slice's two
    const words = typeToWasm(ctx.coercions.get(value) ?? type).length
    return words > 1 ? `(block\n${exprToWat(value, ctx)}\n${Array(words).fill('drop').join('\n')})` : `(drop ${exprToWat(value, ctx)})`
  }
  return storeExpression(type, { base: () => `(i32.const ${place})`, offset: 0 }, value, ctx)
}

// Whether a value is a literal laid out in a cell of its own, whose address
// the module lays out where the value is (data-pack's fieldPlan): a
// `mut` one, `&` of one, or an array literal given for a slice or a pointer
// to an array
function laidOutLiteral(value: AST.Expr, type: ResolvedType, ctx: CodegenContext): boolean {
  let e = ungroup(value)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  if (ctx.cells?.has(value) || ctx.cells?.has(e)) return true
  if (e.kind === 'UnaryExpr' && e.op === '&') {
    const literal = addressedLiteral(e.operand)
    const kinds = ['TupleExpr', 'ArrayExpr', 'RepeatExpr', 'CallExpr']
    return kinds.includes(literal.kind) && ctx.literalRefs.has(literal.span.start)
  }
  const held = unwrap(type)
  const arrayBehind = held.kind === 'slice' || (held.kind === 'pointer' && unwrap(held.pointee).kind === 'array')
  return arrayBehind && (e.kind === 'ArrayExpr' || e.kind === 'RepeatExpr')
}

// The type a numeric builtin computes in, as the checker settled it from all
// of the operands.
function builtinOperandType(expr: AST.CallExpr, ctx: CodegenContext): ResolvedType {
  const type = ctx.types.get(typeKey(expr.span.start, 'BuiltinCall'))
  if (!type) throw new Error(`Missing operand type for builtin call at offset ${expr.span.start}`)
  return type
}

// The scratch local a builtin keeps operand `index` in when it needs the
// value twice.
function builtinScratchLocal(name: string, index: number, expr: AST.CallExpr): string {
  return `__${name}_${index}_${scratchId(expr.span.start)}`
}

// A read of a local, a global or a constant: free to repeat.
const PLAIN_READ = /^\((?:(?:local|global)\.get \$[^\s()]+|(?:i32|i64|f32|f64)\.const [^\s()]+)\s*\)$/

// An operand's code for its first use and for its second, each in the type
// `widened` gives it. A plain read is repeated, unless `between` (what runs
// between the two uses) can change what it reads; anything else is evaluated
// once, into the scratch local.
function useTwice(wat: string, widened: string, scratch: string, between: string): [string, string] {
  if (PLAIN_READ.test(wat) && !changes(between, wat)) return [widened, widened]
  return [`(local.tee $${scratch} ${widened})`, `(local.get $${scratch})`]
}

// min or max of an integer and 0 or 1, where an instruction says it in fewer
// bytes than a select on a comparison does; null where none does. An unsigned
// x is below 1 only where it is 0, so x itself is the test, and min(x, 1) is
// whether x is not 0. A signed x is below 0 where its sign bit is set: spread
// over every bit, it keeps x in min(x, 0) or makes it 0. max(x, 0) keeps its
// select, which binaryen drops where it knows that x is not negative, as it
// does not drop arithmetic that would be shorter otherwise.
function boundedByBit(name: 'min' | 'max', type: ResolvedType, a: { raw: string; wat: string }, b: { raw: string; wat: string }, scratch: (i: number) => string): string | null {
  const signed = isSigned(type)
  if (signed && name === 'max') return null
  const wt = typeToWasmSingle(type)
  const bound = `(${wt}.const ${signed ? 0 : 1})`
  const at = b.wat === bound ? 0 : a.wat === bound ? 1 : null
  if (at === null) return null
  const { raw, wat } = at === 0 ? a : b
  if (!signed && name === 'min') return wt === 'i32' ? `(i32.eqz (i32.eqz ${wat}))` : `(i64.extend_i32_u (i32.eqz (i64.eqz ${wat})))`
  const [x, again] = useTwice(raw, wat, scratch(at), '')
  if (signed) return `(${wt}.and ${x} (${wt}.shr_s ${again} (${wt}.const ${wt === 'i64' ? 63 : 31})))`
  return wt === 'i32' ? `(select ${x} ${bound} ${again})` : `(select ${bound} ${x} (i64.eqz ${again}))`
}

// Handle builtin functions
// Returns null if not a builtin
function builtinToWat(name: string, expr: AST.CallExpr, ctx: CodegenContext): string | null {
  const args = expr.args.filter((a): a is AST.Arg & { value: AST.Expr } => a.value !== null)

  switch (name) {
    // Float-only unary: sqrt, ceil, floor, trunc, nearest
    case 'sqrt':
    case 'ceil':
    case 'floor':
    case 'trunc':
    case 'nearest': {
      if (args.length !== 1) return null
      const type = builtinOperandType(expr, ctx)
      return `(${typeToWasmSingle(type)}.${name} ${exprToWat(args[0].value, ctx)})`
    }

    // Float-only binary: copysign
    case 'copysign': {
      if (args.length !== 2) return null
      const type = builtinOperandType(expr, ctx)
      const a = exprToWat(args[0].value, ctx)
      const b = exprToWat(args[1].value, ctx)
      return `(${typeToWasmSingle(type)}.copysign ${a} ${b})`
    }

    // min/max: native for floats, select for integers
    case 'min':
    case 'max': {
      if (args.length !== 2) return null
      const type = builtinOperandType(expr, ctx)
      const wt = typeToWasmSingle(type)
      // Each operand's own value, and the widening that takes a narrower one
      // to the type computed in: a plain read is cheaper widened twice than kept.
      const [a, b] = args.map((arg) => widenedValue(arg.value, ctx))
      if (isFloat(type)) return `(${wt}.${name} ${a.wat} ${b.wat})`

      const sign = isSigned(type) ? 's' : 'u'
      const nWide = wideIntParts(type)
      if (nWide > 1) return wideCall(nWide, `${name as 'min' | 'max'}_u`, a.wat, b.wat)
      const shorter = boundedByBit(name, type, a, b, (i) => builtinScratchLocal(name, i, expr))
      if (shorter) return shorter
      // select takes both values and the comparison takes them again: a b (a < b).
      // b runs between the two uses of a; nothing runs between the two of b.
      const [a1, a2] = useTwice(a.raw, a.wat, builtinScratchLocal(name, 0, expr), b.wat)
      const [b1, b2] = useTwice(b.raw, b.wat, builtinScratchLocal(name, 1, expr), '')
      return `(select ${a1} ${b1} (${wt}.${name === 'min' ? 'lt' : 'gt'}_${sign} ${a2} ${b2}))`
    }

    // abs: native for floats, conditional negate for signed integers
    case 'abs': {
      if (args.length !== 1) return null
      const type = builtinOperandType(expr, ctx)
      const wt = typeToWasmSingle(type)
      const arg = exprToWat(args[0].value, ctx)
      if (isFloat(type)) return `(${wt}.abs ${arg})`
      // Unsigned integer (a wide one too): abs is identity
      if (!isSigned(type)) return arg
      // select(x, -x, x >= 0). The most negative value has no positive in its
      // type: -x wraps back to it, as negation does.
      const [x, again] = useTwice(arg, arg, builtinScratchLocal(name, 0, expr), '')
      const negated = truncateSubWord(`(${wt}.sub (${wt}.const 0) ${again})`, type)
      return `(select ${x} ${negated} (${wt}.ge_s ${again} (${wt}.const 0)))`
    }

    // Integer-only unary: clz, ctz, popcnt
    case 'clz':
    case 'ctz':
    case 'popcnt': {
      if (args.length !== 1) return null
      const type = builtinOperandType(expr, ctx)
      const wt = typeToWasmSingle(type)
      const count = `(${wt}.${name} ${exprToWat(args[0].value, ctx)})`
      // The result is a u8, an i32 on the stack, whatever the operand's width.
      return wt === 'i64' ? `(i32.wrap_i64 ${count})` : count
    }

    // cstr_len(z) scans a *[!]T for its zero; cstr(z) is the slice of the
    // elements before it, z evaluated once
    case 'cstr_len':
    case 'cstr': {
      if (args.length !== 1) return null
      const from = builtinOperandType(expr, ctx)
      const z = exprToWat(args[0].value, ctx)
      if (name === 'cstr_len') return scannedLength(z, from, ctx)
      const at = scratchLocal(ctx, 'i32')
      // One expression of two values: the length reads the pointer the
      // first part sets, so nothing may take the parts apart
      return `(block (result i32 i32) (local.tee ${at} ${z}) ${scannedLength(`(local.get ${at})`, from, ctx)})`
    }

    // view(T, p): p, as p.u32 is
    case 'view': {
      if (args.length !== 2) return null
      return viewToWat(args[1].value, lookupExprType(expr, ctx), ctx)
    }

    case 'mul_hi': {
      if (args.length !== 2) return null
      const a = exprToWat(args[0].value, ctx)
      const b = exprToWat(args[1].value, ctx)
      ctx.needsMulHi = true
      return callWat('__mul_hi', `${a} ${b}`, 1)
    }

    default:
      return null
  }
}

function callToWat(expr: AST.CallExpr, ctx: CodegenContext): string {
  // A variant's constructor: its tag, then its payload in its slots
  const variant = ctx.variants?.get(expr)
  if (variant !== undefined) return variantToWat(expr, variant, ctx.payloads?.get(expr) ?? null, ctx)

  // A call of a generic compiles as the plain call of its instance that the
  // checker recorded: nothing of the comptime arguments is left. This comes
  // before the builtins, so a generic named max is reachable. A type that is
  // called, Vec(u32)(p, 0, cap), compiles as the struct of its arguments.
  const lowered = ctx.calls.get(expr)
  if (lowered) return lowered.kind === 'CallExpr' ? callToWat(lowered, ctx) : tupleToWat(lowered, ctx)
  // A call of a nested function
  const nested = ctx.nestedCalls.get(expr)
  if (nested) return nestedCallToWat(expr, nested, ctx, false)

  // Get function name
  let funcName: string
  if (expr.callee.kind === 'IdentExpr') {
    funcName = expr.callee.name
  } else {
    // The checker refuses the call of a function value, and a method call
    // comes here as the call it stands for.
    throw new Error(`Cannot call this expression at offset ${expr.span.start}: only a named function is called`)
  }

  // Handle builtin functions. The checker decides which calls are to one (a
  // function the program declares takes the builtin's name, unless a variable
  // in scope hides that function), and marks them.
  const isBuiltin = ctx.types.has(typeKey(expr.span.start, 'BuiltinCall'))
  const builtin = isBuiltin ? builtinToWat(funcName, expr, ctx) : null
  if (builtin !== null) return builtin

  // Struct constructor: a type used as a function. Structs are register-flattened,
  // so constructing one pushes its fields' values in declaration order. One
  // with names among its arguments (Point(y: 2, x: 1)) the checker recorded
  // above as the tuple of its fields in order; here each argument is the
  // field at its place.
  const typeSym = ctx.symbols.get(funcName)
  if (typeSym?.kind === 'type') {
    const structType = RT.unwrap(typeSym.type)
    if (structType.kind === 'tuple') {
      return expr.args.map((arg) => (arg.value ? exprToWat(arg.value, ctx) : '')).join(' ')
    }
  }

  // An inline function's call is its body, put in here
  const watName = ctx.nameMap.get(funcName) ?? funcName
  const inline = ctx.inlined.get(watName)
  if (inline) return inlineCallToWat(expr, inline, ctx)

  // The arguments, by position (a call takes no names), each converted to
  // its parameter's type where the checker says (a pointer to an array to a
  // slice, a widening)
  const args = expr.args.map((arg) => (arg.value ? exprToWat(arg.value, ctx) : '')).filter(Boolean).join(' ')
  // What the call leaves: the values of its type, as the checker typed this
  // call, or of the results of the function a call the checker built names
  const type = ctx.exprTypes.get(expr)
  const callee = ctx.symbols.get(funcName)
  const results = type ? typeToWasm(type).length : callee?.kind === 'func' ? callee.type.returns.flatMap((r) => typeToWasm(r.type)).length : undefined
  return callWat(watName, args, results)
}

// === Inline Functions ===

// An inline function, or an instance of an inline generic (reference 3.5):
// what its body is compiled with where it is put in. Known by the wasm name
// a call of it names, which is the same from every module.
interface InlineTarget {
  decl: AST.FuncDecl
  // Its name in the names of the locals and the block it is put in with: f
  shown: string
  checkResult: TypeCheckResult
  literalRefs: Map<number, { ptr: number; len: number }>
  nameMap: Map<string, string> | undefined
  dataSectionSize: number | undefined
  path: string | undefined
}

// The inline functions each module's code is compiled with, by its check
// result: in a program every module's, by the wasm names its calls give
// them (moduleToWat and programToWat set them for the build, so that each
// build has its own). A function compiled outside a build has its module's.
const inlineBuilds = new WeakMap<TypeCheckResult, Map<string, InlineTarget>>()
function inlineTargetsOf(
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }>,
  nameMap: Map<string, string> | undefined,
  dataSectionSize: number | undefined,
): Map<string, InlineTarget> {
  return inlineBuilds.get(checkResult) ?? inlineTargets(checkResult, literalRefs, nameMap, dataSectionSize)
}

// What can fail in a test build besides the asserts of a test's own file:
// `__assert_fail` is given -(i + 1) for the i-th, and the offset in the test's
// own file for such an assert (programToWatWithTests). Set anew for each build.
let failureSites: FailureSite[] = []

export interface FailureSite {
  path: string
  offset: number
  // The read of a global that is declared with no value, by its name, or that
  // of its part that is not set (`gen`, `heap.items`); else an assert of an
  // inline function of another module, put in at a test's call
  unset?: string
  // A cast whose value is not what it says, by what it says it is
  // (castPromise)
  cast?: { type: string; limit?: bigint }
}

// The inline functions whose bodies are being put in, innermost last
const splicing: AST.FuncDecl[] = []

// A module's inline functions and the instances of its inline generics, by
// the wasm names its nameMap gives them, into `into`.
function inlineTargets(
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }>,
  nameMap: Map<string, string> | undefined,
  dataSectionSize: number | undefined,
  path?: string,
  into = new Map<string, InlineTarget>(),
): Map<string, InlineTarget> {
  const add = (decl: AST.FuncDecl, known: string, shown: string) => {
    into.set(nameMap?.get(known) ?? known, { decl, shown, checkResult, literalRefs, nameMap, dataSectionSize, path })
  }
  for (const fn of checkResult.funcSyms?.keys() ?? []) {
    if (fn.kind === 'FuncDecl' && fn.inline && fn.ident && !isGenericDecl(fn)) add(fn, checkResult.funcNames.get(fn) ?? fn.ident, fn.ident)
  }
  for (const inst of checkResult.instances) {
    if (inst.of.inline && inst.of.ident) add(inst.decl, inst.decl.ident as string, inst.of.ident)
  }
  return into
}

// The inline functions and instances of inline generics whose bodies a
// build puts in somewhere: those a call reaches from what the build emits
// (`roots`: functions, tests), or from a body put in. The others emit
// nothing at all: no nested function, no data (3.5).
type InlineRoot = { node: AST.FuncDecl | AST.TestDecl; checkResult: TypeCheckResult; nameMap: Map<string, string> | undefined }
function splicedInline(roots: readonly InlineRoot[], targets: ReadonlyMap<string, InlineTarget>): Set<AST.FuncDecl> {
  const spliced = new Set<AST.FuncDecl>()
  const seen = new WeakSet<object>()
  const queue = [...roots]
  for (const { node, checkResult, nameMap } of queue) {
    if (node.kind === 'FuncDecl' && node.inline) spliced.add(node)
    const walk = (n: unknown): void => {
      if (Array.isArray(n)) {
        for (const item of n) walk(item)
        return
      }
      if (!n || typeof n !== 'object' || seen.has(n)) return
      seen.add(n)
      const kind = (n as { kind?: unknown }).kind
      // (a test in a test is a root of its own, with its own imports; a type
      // an instance is given is no code, and leads to the functions it names)
      if (kind === 'TypeFuncDecl' || kind === 'TestDecl' || kind === 'BoundType') return
      if (kind === 'CallExpr') {
        const call = n as AST.CallExpr
        const lowered = checkResult.calls.get(call)
        if (lowered) walk(lowered)
        else if (call.callee.kind === 'IdentExpr' && !checkResult.nestedCalls.has(call) && !checkResult.types.has(typeKey(call.span.start, 'BuiltinCall'))) {
          const target = targets.get(nameMap?.get(call.callee.name) ?? call.callee.name)
          if (target && !spliced.has(target.decl)) {
            spliced.add(target.decl)
            queue.push({ node: target.decl, checkResult: target.checkResult, nameMap: target.nameMap })
          }
        }
      }
      for (const [key, value] of Object.entries(n)) if (key !== 'span' && typeof value === 'object') walk(value)
    }
    walk(node.kind === 'FuncDecl' ? node.body : node.children)
  }
  return spliced
}

// The inline functions a build puts in and the instances it leaves out,
// which decide each other: an instance only the bodies of inline functions
// ask for is in the build where one of them is put in, and what an instance
// calls is put in where the instance is in the build. From nothing put in,
// each round adds what the last one's instances call, until none is added.
function inlineBuild(
  roots: (left: Map<string, Set<string>>) => InlineRoot[],
  targets: ReadonlyMap<string, InlineTarget>,
  leftOf: (spliced: ReadonlySet<AST.FuncDecl>) => Map<string, Set<string>>,
): { spliced: Set<AST.FuncDecl>; left: Map<string, Set<string>> } {
  let spliced = new Set<AST.FuncDecl>()
  for (;;) {
    const left = leftOf(spliced)
    const next = splicedInline(roots(left), targets)
    if (next.size === spliced.size) return { spliced, left }
    spliced = next
  }
}


// Whether an offset of a module's source is in an inline function, or an
// instance of an inline generic, that a build does not put in anywhere (or
// in an inline generic, which is put in only as its instances are), or in
// an instance the build leaves out (`left`)
function unsplicedIn(checkResult: TypeCheckResult, spliced: ReadonlySet<AST.FuncDecl>, left?: ReadonlySet<string>): (offset: number) => boolean {
  const spans: AST.Span[] = []
  for (const inst of checkResult.instances) if (left?.has(inst.name)) spans.push(inst.decl.span)
  for (const fn of checkResult.funcSyms?.keys() ?? []) {
    if (fn.kind === 'FuncDecl' && fn.inline && (isGenericDecl(fn) || !spliced.has(fn))) spans.push(fn.span)
  }
  for (const inst of checkResult.instances) if (inst.of.inline && !spliced.has(inst.decl)) spans.push(inst.decl.span)
  return (offset) => spans.some((span) => offset >= span.start && offset < span.end)
}

// A call of an inline function: its body put in at the call (reference
// 3.5). Each argument is evaluated once, in order, into the local of its
// parameter; the body's parameters and variables are locals of the caller,
// named after the function, the variable and the call
// (`$__f_x_N`), apart from every other. A return that is not the body's last
// statement leaves the block the body is then put in, `$__inline_f_N`, with
// its value.
function inlineCallToWat(expr: AST.CallExpr, target: InlineTarget, ctx: CodegenContext): string {
  const { decl, checkResult } = target
  // The checker refuses an inline function that calls itself
  if (splicing.includes(decl)) throw new BuildError(`inline '${target.shown}' calls itself: its body would be put in at its own calls without end; declare it without inline`, scratchId(expr.span.start))
  const sym = checkResult.funcSyms?.get(decl) ?? checkResult.symbols.get(checkResult.funcNames.get(decl) ?? decl.ident ?? '')
  if (sym?.kind !== 'func') throw new Error(`inline function ${target.shown} not found in symbols`)
  const type = sym.type
  // The arguments, evaluated where the call is
  const args = expr.args.flatMap((arg) => (arg.value ? [exprToWat(arg.value, ctx)] : []))

  const sub = createContext(checkResult, target.literalRefs, target.nameMap, target.dataSectionSize)
  sub.shallow = ctx.shallow
  sub.testMode = ctx.testMode
  sub.assertPath = target.checkResult.calls === ctx.calls ? ctx.assertPath : target.path
  const locals: LocalDecl[] = []
  const paramNames = type.params.map((param) => {
    if (!param.name) return null
    const names = claimLocals(sub, param.name, param.type, locals)
    sub.params.set(param.name, names)
    return names
  })
  const results = decl.body.kind === 'Block' ? type.returns.filter((r) => r.name) : []
  locals.push(...collectLocals(decl.body, sub, checkResult, results))
  sub.localNames = new Set(locals.map((l) => l.name))
  sub.resultGets = results.flatMap((r) => sub.locals.get(r.name as string) ?? []).map((n) => `(local.get $${n})`).join(' ')

  const n = scratchId(expr.span.start)
  const last = decl.body.kind === 'Block' ? decl.body.stmts.at(-1) : undefined
  const tail = last?.kind === 'ReturnStmt' && !last.when ? last : null
  const exit = { label: `$__inline_${target.shown}_${n}`, tail, used: false }
  sub.inlineExit = exit
  const implicit = results.length > 0 && decl.body.kind === 'Block' && !blockTerminates(decl.body.stmts, sub, 'assignment')
  splicing.push(decl)
  let body: string
  try {
    const write = () => bodyToWat(decl.body, sub, decl.body.kind === 'ArrowBody', implicit ? sub.resultGets : '')
    body = target.path === undefined ? write() : inModule(target.path, write)
  } finally {
    splicing.pop()
  }
  const resultTypes = type.returns.flatMap((r) => typeToWasm(r.type))
  // A body that gives a value and does not end in it cannot reach its end
  if (resultTypes.length > 0 && decl.body.kind === 'Block' && !implicit && !tail) body += '\n(unreachable)'

  // Each local of the body, its own and those of the inline calls in it,
  // takes a name of the caller's that no other local has
  const renamed = new Map<string, string>()
  ctx.localNames ??= new Set()
  ctx.scratch ??= []
  for (const l of [...locals, ...(sub.scratch ?? [])]) {
    if (renamed.has(l.name)) continue
    let name = `__${target.shown}_${l.name}_${n}`
    while (ctx.localNames.has(name) || ctx.claimed?.has(name)) name += '_'
    ctx.localNames.add(name)
    renamed.set(l.name, name)
    ctx.scratch.push({ name, type: l.type, at: expr.span.start, spliced: true })
  }
  const rename = (wat: string) =>
    wat.replace(/\(local\.(get|set|tee)\s+\$([^\s()]+)/g, (all, op: string, name: string) => {
      const to = renamed.get(name)
      return to === undefined ? all : `(local.${op} $${to}`
    })
  const sets = type.params.map((param, i) => {
    const names = paramNames[i]
    const arg = args[i] ?? ''
    return names ? setLocals(names.map((name) => `$${renamed.get(name)}`), arg) : dropped(arg, param.type)
  })
  const code = [...sets, rename(body)].filter(Boolean).join('\n')
  const result = resultTypes.length > 0 ? ` (result ${resultTypes.join(' ')})` : ''
  // A call put in is one expression of its results, as a call is: always a
  // block of the function's results, whatever the body is. What reads the
  // text reads the block's results (oneValue), never the parts in it. A
  // return before the end leaves the block; any other block is no
  // instruction of the function's, and is taken out when the function is
  // written (unsplice).
  return `(block ${exit.used ? exit.label : SPLICE}${result}\n${code}\n)`
}

// The label of the block an inline function's body put in at a call is, as
// one expression, where no return leaves it (inlineCallToWat)
export const SPLICE = '$__splice'

// A function's WAT without the blocks of calls put in that no branch leaves:
// a block's instructions are what it is, side by side, so the function is
// the one written by hand with the body in place.
function unsplice(wat: string): string {
  const header = new RegExp(`\\(block \\${SPLICE}(?:\\s*\\(result[^()]*\\))?`, 'y')
  for (let at = wat.lastIndexOf(`(block ${SPLICE}`); at >= 0; at = at === 0 ? -1 : wat.lastIndexOf(`(block ${SPLICE}`, at - 1)) {
    header.lastIndex = at
    const opened = header.exec(wat)
    if (!opened) continue
    let depth = 0
    let end = at
    for (; end < wat.length; end++) {
      if (wat[end] === '(') depth++
      else if (wat[end] === ')' && --depth === 0) break
    }
    wat = `${wat.slice(0, at)}${wat.slice(at + opened[0].length, end)}${wat.slice(end + 1)}`
  }
  return wat
}

// The alignment an address given to the host promises (type-system 5.17):
// a pointer to, or a slice or many-pointer of, an extern struct (or a fixed
// array of them) points at a multiple of the struct's alignment, which C
// reading it in place counts on. 1 for anything else: a packed struct's
// fields are packed, and wasm needs no alignment.
function externAlign(type: ResolvedType): number {
  const u = unwrap(type)
  let target: ResolvedType | null = null
  if (u.kind === 'pointer') {
    const pointee = unwrap(u.pointee)
    target = pointee.kind === 'array' ? pointee.element : u.pointee
  } else if (u.kind === 'slice') target = u.element
  if (!target) return 1
  const extern = (t: ResolvedType): boolean => {
    const v = unwrap(t)
    return v.kind === 'tuple' ? !!v.extern : v.kind === 'array' && RT.isValueArray(v) && extern(v.element)
  }
  return extern(target) ? RT.alignOf(target) : 1
}

// The addresses among the wasm values of a type held by value that the host
// is promised aligned (externAlign): how each is read, as an i32, from the
// value `at` reads value i of, its alignment, and what must hold for it to be
// there: a slice is not empty, an enum holds the variant whose payload it is
// in (its slots, enumSlots, a 64-bit one wrapped). A struct's and an
// array's are its parts'. A none is the address 0, which is aligned.
type AddressCheck = { addr: string; align: number; when: string[] }
type Slot = { wat: string; wide: boolean }
function hostAddressChecks(type: ResolvedType, at: (i: number) => Slot, from = 0): AddressCheck[] {
  const u = unwrap(type)
  const align = externAlign(u)
  // A value as an i32: one in a 64-bit enum slot is wrapped, once
  const word = (i: number): string => {
    const slot = at(i)
    return slot.wide ? `(i32.wrap_i64 ${slot.wat})` : slot.wat
  }
  if (align > 1) {
    const addr = word(from)
    if (u.kind === 'slice') {
      return [{ addr, align, when: [`(i32.ne ${word(from + 1)} (i32.const 0))`] }]
    }
    return [{ addr, align, when: [] }]
  }
  if (u.kind === 'tuple') {
    let i = from
    return u.fields.flatMap((f) => {
      const found = hostAddressChecks(f.type, at, i)
      i += typeToWasm(f.type).length
      return found
    })
  }
  if (u.kind === 'array' && RT.isValueArray(u)) {
    const width = typeToWasm(u.element).length
    return Array.from({ length: u.sizes?.[0] as number }, (_, k) => hostAddressChecks(u.element, at, from + k * width)).flat()
  }
  if (u.kind === 'enum') {
    const slots = RT.enumSlots(u)
    const slot = (j: number): Slot => {
      const held = at(from + 1 + j)
      return { wat: held.wat, wide: held.wide || slots[j] === 'i64' }
    }
    // One that several variants have is made once
    const found = new Map<string, { check: AddressCheck; ks: number[] }>()
    u.variants.forEach((v, k) => {
      if (!v.fields || v.fields.length === 0) return
      for (const check of hostAddressChecks(RT.tuple(v.fields), slot)) {
        const key = JSON.stringify(check)
        const same = found.get(key)
        if (same) same.ks.push(k)
        else found.set(key, { check, ks: [k] })
      }
    })
    return [...found.values()].map(({ check, ks }) => {
      const test = tagIn(word(from), ks, u.variants.length, false)
      return test === null ? check : { ...check, when: [test, ...check.when] }
    })
  }
  return []
}

// An imported function that is given addresses the host is promised
// aligned, or gives back what is checked where it comes in (hostChecks), is
// imported under a name of its own, and called through a function of its
// name that checks them where they cross, and traps on a misaligned or
// outside one. So every call is checked, however it is reached: a method
// call, a comptime function parameter, another module's generic.
function hostWrapper(name: string, params: ResolvedType[], returns: ResolvedType[]): { inner: string; wat: string } | null {
  const checks: AddressCheck[] = []
  let base = 0
  for (const p of params) {
    const from = base
    checks.push(...hostAddressChecks(p, (j) => ({ wat: `(local.get ${from + j})`, wide: false })))
    base += typeToWasm(p).length
  }
  const tests = checks.map((c) => [...c.when, `(i32.and ${c.addr} (i32.const ${c.align - 1}))`]
    .reduceRight((then, test) => `(if ${test} (then ${then}))`, '(unreachable)'))
  // No other name holds a % not followed by two hex digits (unnamedImportWat)
  const inner = `${name}%host`
  const wat = crossing(name, inner, params, returns, tests, true)
  return wat ? { inner, wat } : null
}

// A function `name` of the wasm values of `params` and `returns` that calls
// `callee` with its parameters and gives back its results: `before` first,
// on its parameters (the locals 0 on), and, where `checked`, the hostChecks
// of what it gives back after. Null where it would check nothing.
function crossing(name: string, callee: string, params: ResolvedType[], returns: ResolvedType[], before: string[], checked: boolean): string | null {
  const flat = params.flatMap((p) => typeToWasm(p))
  const results = RT.tuple(returns.map((type) => ({ name: null, type })))
  const wasm = typeToWasm(results)
  const locals = wasm.map((_, i) => String(flat.length + i))
  const after = checked ? hostChecks(results, locals) : []
  if (before.length === 0 && after.length === 0) return null
  const call = `(call $${callee} ${flat.map((_, i) => `(local.get ${i})`).join(' ')})`
  // One result is kept by the first check that reads it (local.tee), which
  // is the first read of it in the check's folded text
  const tee = wasm.length === 1 && after.length > 0 ? after[0].replace(`(local.get ${locals[0]})`, () => `(local.tee ${locals[0]} ${call})`) : null
  const out = after.length === 0 ? [call] : tee && tee !== after[0] ? [tee, ...after.slice(1), `(local.get ${locals[0]})`] : [
    call,
    [...locals].reverse().map((l) => `(local.set ${l})`).join(' '),
    ...after,
    locals.map((l) => `(local.get ${l})`).join(' '),
  ]
  return [
    `  (func $${name} ${flat.map((w) => `(param ${w})`).join(' ')}${wasm.length ? ` (result ${wasm.join(' ')})` : ''}${after.length ? ` (local ${wasm.join(' ')})` : ''}`,
    ...[...before, ...out].map((t) => `    ${t}`),
    '  )',
  ].join('\n')
}

// The registers a captured variable has in the function being emitted: the
// capture parameters it takes for it, or its own locals there (N21).
function captureRegsOf(v: CapturedVar, ctx: CodegenContext): string[] {
  const regs = ctx.captureRegs?.get(v.id) ?? ctx.locals.get(v.name) ?? ctx.params.get(v.name)
  if (!regs) throw new Error(`no registers for the captured variable '${v.name}'`)
  return regs
}

// A call of a nested function (N23): its arguments,
// then the registers of what it captures, the call, and the registers of
// what it writes assigned back from its last results, last first. In the
// middle of an expression that is a block whose value is the call's own
// results; as a statement (`statement`) it is the instructions as they are.
function nestedCallToWat(expr: AST.CallExpr, info: NestedCall, ctx: CodegenContext, statement: boolean): string {
  // A call takes no names: each argument is a value (the checker refuses
  // the others).
  const args = expr.args.map((arg) => (arg.value ? exprToWat(arg.value, ctx) : '')).filter(Boolean)
  const gets = info.captures.flatMap((v) => captureRegsOf(v, ctx).map((n) => `(local.get $${n})`))
  const watName = ctx.nameMap.get(info.callee) ?? info.callee
  const operands = [...args, ...gets]
  const own = info.returns.flatMap((t) => typeToWasm(t))
  const call = callWat(watName, operands.join(' '), own.length + info.writes.flatMap((v) => captureRegsOf(v, ctx)).length)
  if (info.writes.length === 0) return call
  const sets = info.writes.flatMap((v) => captureRegsOf(v, ctx)).reverse().map((n) => `(local.set $${n})`).join(' ')
  if (statement) return `${call} ${sets}`
  return `(block${own.length ? ` (result ${own.join(' ')})` : ''} ${call} ${sets})`
}

// The call an expression is, where that is a call that passes captured
// variables, through what the checker compiles it as
function nestedCallOf(expr: AST.Expr, ctx: CodegenContext): { call: AST.CallExpr; info: NestedCall } | null {
  let e: AST.Expr | AST.TupleExpr | undefined = ungroup(expr)
  while (e?.kind === 'CallExpr') {
    const info = ctx.nestedCalls.get(e)
    if (info) return { call: e, info }
    e = ctx.calls.get(e)
  }
  return null
}

// === Places ===
//
// An expression that names a variable, or part of one, is a place: it can be
// read without evaluating anything else, and it can be assigned. A place is
// either registers (wasm locals, or wasm globals for a module global) or an
// address in linear memory. Any other expression is a value on the stack.

// Parentheses around one expression parse as a group or a one-element tuple.
function ungroup(expr: AST.Expr): AST.Expr {
  if (expr.kind === 'GroupExpr') return ungroup(expr.expr)
  if (expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name && expr.elements[0].value) {
    return ungroup(expr.elements[0].value)
  }
  return expr
}

// Which of a value's wasm values one member of it covers: a field of a struct
// or tuple (p.y, t.1), the ptr or len of a slice, or an element of a fixed
// array at a constant index (v[2]). Null for anything else, such as a field
// reached through a pointer. The values are worked out only when asked for,
// once the object is known to be held: it may be a value in memory, never
// laid out (p.a[1] in p.a[1][0] for a p: *S), and only a value that is held
// is within MAX_TYPE_PARTS counted by value.
function memberOf(expr: AST.Expr, ctx: CodegenContext): { object: AST.Expr; values: () => { start: number; count: number } } | null {
  if (expr.kind !== 'MemberExpr' && expr.kind !== 'IndexExpr') return null
  const object = ungroup(expr.object)
  const objType = lookupExprType(object, ctx)
  if (!objType) return null
  const u = unwrap(objType)
  const width = (t: ResolvedType) => typeToWasm(t).length
  if (expr.kind === 'IndexExpr') {
    const index = evalComptimeIndex(expr.index, ctx)
    // An array literal indexed where it is written ([a, b][1]) is its
    // elements on the stack, as a value array is: no memory is read.
    const held = u.kind === 'array' && RT.isValueArray(u)
    if (!held || index === null) return null
    return { object, values: () => ({ start: index * width(u.element), count: width(u.element) }) }
  }
  const member = expr.member
  if (u.kind === 'slice' && member.kind === 'field' && (member.name === 'ptr' || member.name === 'len')) {
    return { object, values: () => ({ start: member.name === 'ptr' ? 0 : 1, count: 1 }) }
  }
  if (u.kind !== 'tuple' || (member.kind !== 'field' && member.kind !== 'index')) return null
  const index = member.kind === 'index' ? member.value : RT.fieldIndex(u.fields, member.name)
  if (index < 0 || index >= u.fields.length) return null
  return {
    object,
    values: () => ({ start: fieldStarts(u.fields)[index], count: width(u.fields[index].type) }),
  }
}

// Where the wasm values of each field of a struct or tuple start among its
// own, worked out once for its fields
const startsOf = new WeakMap<readonly RT.ResolvedField[], number[]>()

function fieldStarts(fields: readonly RT.ResolvedField[]): number[] {
  let starts = startsOf.get(fields)
  if (!starts) {
    let at = 0
    starts = fields.map((f) => {
      const start = at
      at += typeToWasm(f.type).length
      return start
    })
    startsOf.set(fields, starts)
  }
  return starts
}

interface Registers {
  names: string[]
  global: boolean
  // In a test build, for the values of a global declared with no value: what
  // each read of one checks, where it is a plain pointer's (unsetParts)
  unset?: (UnsetPart | null)[]
}

// A plain pointer among the values of a global that is declared with no
// value, which is 0 until the program sets it
interface UnsetPart {
  // `gen`, `heap.items`
  shown: string
  // Where the value is a slot of an enum: the tags, each of which is 0 where
  // it is the pointer
  tags: { name: string; type: string }[]
  // The wasm type it is held in
  slot: string
}

// Which of the values of a global of this type are plain pointers that may not
// be set yet, by the names of its wasm globals. Of an enum these are its first
// variant's, which all zeros stand for: any other value of it is one the program
// gave it, pointers and all.
function unsetParts(type: ResolvedType, shown: string, names: string[]): (UnsetPart | null)[] {
  const types = typeToWasm(type)
  const parts: (UnsetPart | null)[] = names.map(() => null)
  const walk = (written: ResolvedType, at: number, path: string, tags: UnsetPart['tags']): void => {
    const t = unwrap(written)
    if (t.kind === 'pointer' && !t.optional) {
      parts[at] = { shown: path, tags, slot: types[at] }
    } else if (t.kind === 'tuple') {
      const starts = fieldStarts(t.fields)
      for (const [i, f] of t.fields.entries()) walk(f.type, at + starts[i], `${path}.${f.name ?? i}`, tags)
    } else if (t.kind === 'array' && RT.isValueArray(t)) {
      const width = typeToWasm(t.element).length
      for (let i = 0; i < t.sizes[0]; i++) walk(t.element, at + i * width, `${path}[${i}]`, tags)
    } else if (t.kind === 'enum') {
      const fields = t.variants[0].fields ?? []
      const starts = fieldStarts(fields)
      for (const [i, f] of fields.entries()) walk(f.type, at + 1 + starts[i], path, [...tags, { name: names[at], type: types[at] }])
    }
  }
  walk(type, 0, shown, [])
  return parts
}

// Whether what a program is trusted with is checked, the read of a global
// that is not set and a cast's promise: in a test build alone (reference 12.5)
let trustChecked = false
// The functions of cast checks that the build calls, by name
const castChecks = new Set<string>()
// The module whose code is being written
let modulePath = ''

// The wasm globals that hold a module global: one per wasm value, so a slice
// or struct global is several, named like a local's parts (see claimGlobals).
// `watName` is the global's name in the WAT, where the module's names do
// not give it (a global a test imports).
function globalNames(name: string, type: ResolvedType, ctx: CodegenContext, watName = ctx.nameMap.get(name) ?? name): string[] {
  return programGlobals.get(ctx.symbols)?.get(watName) ?? flatSuffixes(type).map((suffix) => `${watName}${suffix}`)
}

// The wasm globals of the globals of a program, by the name each global is
// known by in the WAT (its module's prefix and its name), for the symbols of
// each of its modules.
const programGlobals = new WeakMap<object, Map<string, string[]>>()

// Names the wasm globals of the globals a module declares or imports from
// the host, into `into`. As with locals (claimLocals), the parts of a global
// `g` of a struct with a field `x` would be named like a global `g_x`; a
// name goes to the first global that asks for it, in the order of the
// module, and a later one gets all its names with a prefix, `_1_`, `_2_`.
// Two modules' globals never meet: a module's names carry its prefix.
function claimGlobals(module: AST.Module, symbols: Map<string, CheckSymbol>, nameMap: Map<string, string>, into: Map<string, string[]>): void {
  const claimed = new Set<string>()
  const claim = (name: string) => {
    const sym = symbols.get(name)
    if (sym?.kind !== 'global') return
    const watName = nameMap.get(name) ?? name
    const modulePrefix = watName.slice(0, watName.length - name.length)
    into.set(watName, claimGlobalNames(name, sym.type, claimed).map((w) => `${modulePrefix}${w}`))
  }
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern') claim(item.pattern.name)
    if (item.kind === 'ImportDecl' && !isSourceImport(item.module)) {
      for (const imported of item.items) if (imported.item.kind === 'ImportGlobal') claim(imported.item.ident)
    }
  }
}

// The names of the wasm globals of a global `name` of this type, none of
// them one that `claimed` holds, which then holds them too.
function claimGlobalNames(name: string, type: ResolvedType, claimed: Set<string>): string[] {
  const suffixes = flatSuffixes(type)
  for (let n = 0; ; n++) {
    const names = suffixes.map((suffix) => `${n === 0 ? '' : `_${n}_`}${name}${suffix}`)
    // Two parts of one global named alike take names apart, as a local's do.
    apart(names, n, (i, k) => {
      const w = `_${k}_${name}${suffixes[i]}`
      return claimed.has(w) ? null : w
    })
    if (names.some((w) => claimed.has(w))) continue
    for (const w of names) claimed.add(w)
    return names
  }
}

// The registers that hold an expression's value, in order, when it names a
// variable or a member of one: point.x is $point_x, rect.origin is
// $rect_origin_x and $rect_origin_y.
function registersOf(expr: AST.Expr, ctx: CodegenContext): Registers | null {
  expr = ungroup(expr)
  if (expr.kind === 'IdentExpr') {
    const names = ctx.locals.get(expr.name) ?? ctx.params.get(expr.name)
    if (names) return { names, global: false }
    const sym = namedSymbol(expr, ctx)
    if (sym?.kind !== 'global') return null
    const own = globalNames(expr.name, sym.type, ctx)
    return trustChecked && sym.unset ? { names: own, global: true, unset: unsetParts(sym.type, expr.name, own) } : { names: own, global: true }
  }
  // The variable first: only then is the value in registers to be counted
  const of = memberOf(expr, ctx)
  const object = of && registersOf(of.object, ctx)
  if (!of || !object) return null
  const member = of.values()
  if (member.start + member.count > object.names.length) return null
  const held = <T>(all: T[]) => all.slice(member.start, member.start + member.count)
  return { names: held(object.names), global: object.global, unset: object.unset && held(object.unset) }
}

// The values of registers, read by the expression at `at`. In a test build a
// plain pointer of a global declared with no value is checked to be set.
function registersToWat(regs: Registers, at: number): string {
  return regs.names.map((n, i) => {
    const get = `(${regs.global ? 'global' : 'local'}.get $${n})`
    const part = regs.unset?.[i]
    return part ? checkedSet(get, part, at) : get
  }).join(' ')
}

function checkedSet(get: string, part: UnsetPart, at: number): string {
  // A slot of an enum may be an i64, which holds the pointer extended
  const test = [...part.tags.map(({ name, type }) => `(${type}.eqz (global.get $${name}))`), `(${part.slot}.eqz ${get})`]
    .reduce((a, b) => `(i32.and ${a} ${b})`)
  const site = -failureSites.push({ path: modulePath, offset: at % INSTANCE_STRIDE, unset: part.shown })
  return `(block (result ${part.slot}) (if ${test} (then (call $__assert_fail (i32.const ${site})) (unreachable))) ${get})`
}

// Assigns a value to registers. A value of several parts is set part by part
// when it is written out that way. If a later part reads a register that an
// earlier part sets (p = Point(p.y, p.x)) it would see the new value, so then,
// as for a value that arrives in one piece, the whole value goes on the stack
// first. Nothing reads the registers of a variable that is new.
function setRegisters(regs: Registers, value: string, isNew = false): string {
  const { names } = regs
  const set = regs.global ? 'global.set' : 'local.set'
  if (names.length === 1) return `(${set} $${names[0]} ${value})`
  const parts = trySplitMultiValue(value, names.length)
  // A read is a get, a tee or a set of the register (a later part that sets
  // one would see its value replaced), the name a whole token: the
  // same name elsewhere, such as a label's (br $p_x), is no read. A call may
  // read any global. Each part is gone through once and the names it reads
  // are looked up, so the time is linear in the parts.
  const order = new Map(names.map((name, i) => [name, i]))
  const access = regs.global ? /\(global\.(?:get|tee|set) \$([^\s()]+)(?=[\s)])/g : /\(local\.(?:get|tee|set) \$([^\s()]+)(?=[\s)])/g
  const readsEarlier = (part: string, i: number) =>
    (regs.global && i > 0 && /\((?:call|call_indirect)\b/.test(part)) ||
    [...part.matchAll(access)].some(([, name]) => (order.get(name) ?? i) < i)
  if (parts && (isNew || !parts.some(readsEarlier))) {
    return names.map((n, i) => `(${set} $${n} ${parts[i]})`).join('\n')
  }
  // An if that gives two sets them in its arms, not over the stack, where an
  // arm computes one: two sets more, for which wasm-opt knows what each is.
  const last = names.length === 2 && value.endsWith(')') ? topParts(value).at(-1) ?? '' : ''
  const arms = /^\(if\s+\(result\s+\w+\s+\w+\s*\)/.test(last) ? topParts(last.slice(last.indexOf(')') + 1, last.lastIndexOf(')'))) : []
  if (arms.length === 3) {
    const [yes, no] = arms.slice(1).map((arm) => arm.slice('(then '.length, arm.lastIndexOf(')')).trim())
    const reads = (arm: string) => !!trySplitMultiValue(arm, 2)?.every(isSimple)
    if (!reads(yes) || !reads(no)) {
      return `${value.slice(0, value.length - last.length)}(if ${arms[0]} (then ${setRegisters(regs, yes, isNew)}) (else ${setRegisters(regs, no, isNew)}))`
    }
  }
  return [value, ...[...names].reverse().map((n) => `(${set} $${n})`)].join('\n')
}

// The parts of some WAT, one after another
function topParts(wat: string): string[] {
  const parts: string[] = []
  let depth = 0
  let start = 0
  for (let i = 0; i < wat.length; i++) {
    if (wat[i] === '(' && depth++ === 0) start = i
    else if (wat[i] === ')' && --depth === 0) parts.push(wat.slice(start, i + 1))
  }
  return parts
}

// A slice's pointer, from the (ptr, len) pair. The length is still computed
// if it could trap or has effects.
function slicePointer(slice: string): string {
  const parts = trySplitMultiValue(slice, 2)
  return parts && isDroppable(parts[1]) ? parts[0] : `(block (result i32) ${slice} (drop))`
}

// The address of the element an index expression names: base + index * stride.
function elementAddress(expr: AST.IndexExpr, ctx: CodegenContext): string {
  const objType = lookupExprType(expr.object, ctx)
  let base = exprToWat(expr.object, ctx)
  const index = exprToWat(expr.index, ctx)
  // For slice objects, extract just the pointer (first component)
  if (objType?.kind === 'slice') base = slicePointer(base)
  return indexedAddress(expr.object, base, index, ctx)
}

// Where an expression's value lies in memory, when it names a place there: an
// indexed element (xs[i]), a dereference (p.*), a field reached through a
// pointer (p.x reads the struct p points to), or a member of any of those
// (xs[i].b.c), or the one of two such places that a `??` gives. The address is
// `base`, made when asked for, plus a constant.
interface MemoryPlace {
  base: () => string
  offset: number
}

function memoryPlace(expr: AST.Expr, ctx: CodegenContext): MemoryPlace | null {
  expr = ungroup(expr)
  if (expr.kind === 'CoalesceExpr') return coalescedPlace(expr, ctx)
  if (expr.kind !== 'MemberExpr' && expr.kind !== 'IndexExpr') return null
  const object = ungroup(expr.object)
  const objType = lookupExprType(object, ctx)
  if (!objType) return null
  const u = unwrap(objType)

  if (expr.kind === 'IndexExpr') {
    if (u.kind === 'array' && RT.isValueArray(u)) {
      // An element of a fixed array is in memory when the array is.
      const index = evalComptimeIndex(expr.index, ctx)
      const stride = byteSize(u.element)
      const array = memoryPlace(object, ctx)
      if (index === null || stride === null || !array) return null
      return { base: array.base, offset: array.offset + index * stride }
    }
    return { base: () => elementAddress(expr, ctx), offset: 0 }
  }

  const member = expr.member
  if (member.kind === 'deref') return { base: () => exprToWat(object, ctx), offset: 0 }
  if (member.kind !== 'field' && member.kind !== 'index') return null
  const field = member.kind === 'field' ? member.name : member.value
  if (u.kind === 'pointer') {
    const offset = fieldOffset(u.pointee, field)
    return offset === null ? null : { base: () => exprToWat(object, ctx), offset }
  }
  const offset = fieldOffset(u, field)
  const struct = offset === null ? null : memoryPlace(object, ctx)
  return struct && offset !== null ? { base: struct.base, offset: struct.offset + offset } : null
}

// Where the value of xs[i] ?? other lies, where both lie in memory as what the
// `??` gives: so a part of it is read alone, and it is copied as any place is.
function coalescedPlace(expr: AST.CoalesceExpr, ctx: CodegenContext): MemoryPlace | null {
  const index = ungroup(expr.expr)
  const type = ctx.types.get(typeKey(expr.span.start, 'CoalesceBinding'))
  if (!type || index.kind !== 'IndexExpr' || holdsOptionals(index, ctx)) return null
  if (alwaysPresent(index, ctx)) return memoryPlace(index, ctx)
  const same = (e: AST.Expr) => {
    const t = lookupExprType(ungroup(e), ctx)
    return !!t && RT.sameInMemory(t, type)
  }
  if (!same(index) || !same(expr.fallback) || !memoryPlace(expr.fallback, ctx)) return null
  return {
    offset: 0,
    base: () => {
      const uid = scratchId(expr.span.start)
      const at = checkedIndex(index.object, index.index, namedParts('coal', uid), ctx)
      if (!at) throw new Error(`No length to check the index at offset ${index.span.start} against`)
      const address = `(if (result i32) ${at.fits} (then ${indexedAddress(index.object, at.ptr, at.idx, ctx)}) (else ${lvalueAddressOf(expr.fallback, ctx)}))`
      return at.setup.length === 0 ? address : `(block (result i32) ${at.setup.join(' ')} ${address})`
    },
  }
}

function lvalueAddressOf(expr: AST.Expr, ctx: CodegenContext): string | null {
  const place = memoryPlace(expr, ctx)
  if (!place) return null
  return place.offset === 0 ? place.base() : `(i32.add ${place.base()} (i32.const ${place.offset}))`
}

// Keeps `count` of the values an expression leaves on the stack, from `start`.
// When the expression is written out value by value, none has effects and the
// others cannot trap (Point(7, 1 / n).x still divides), the others are just
// left out. Otherwise it is evaluated whole and the others are dropped; the
// kept values wait in scratch locals while the ones under them go.
function selectValues(wat: string, types: string[], start: number, count: number, ctx: CodegenContext): string {
  const parts = trySplitMultiValue(wat, types.length)
  const kept = (i: number) => i >= start && i < start + count
  if (parts?.every((part, i) => kept(i) ? isRepeatable(part) : isDroppable(part))) return parts.slice(start, start + count).join(' ')
  const results = types.slice(start, start + count)
  const code = [wat, ...Array(types.length - start - count).fill('(drop)')]
  if (start > 0) {
    const temps = results.map((t) => scratchLocal(ctx, t))
    code.push(...[...temps].reverse().map((t) => `(local.set ${t})`))
    code.push(...Array(start).fill('(drop)'))
    code.push(...temps.map((t) => `(local.get ${t})`))
  }
  return `(block${results.length > 0 ? ` (result ${results.join(' ')})` : ''} ${code.join(' ')})`
}

// A member of a struct that is neither in a variable nor in memory but on the
// stack, such as a call's result: f().size.x. Follows the members down to that
// value and keeps the wasm values the last one covers. Null when there is no
// such struct; a slice on the stack (f().len) has its own form in memberToWat.
function memberOfStackValue(expr: AST.Expr, ctx: CodegenContext): string | null {
  // Down to the value the members are of, and only then, where it is on the
  // stack, which of its values they cover (see memberOf)
  const members: { values: () => { start: number; count: number } }[] = []
  let object = ungroup(expr)
  for (let member = memberOf(object, ctx); member; member = memberOf(object, ctx)) {
    members.push(member)
    object = member.object
  }
  if (members.length === 0) return null
  const type = lookupExprType(object, ctx)
  if (!type || unwrap(type).kind === 'slice' || registersOf(object, ctx) || memoryPlace(object, ctx)) return null
  const covered = members.map((m) => m.values())
  const start = covered.reduce((n, m) => n + m.start, 0)
  return selectValues(exprToWat(object, ctx), typeToWasm(type), start, covered[0].count, ctx)
}

// The pointer (0) or the length (1) of the slice expr.object.
function slicePartToWat(expr: AST.MemberExpr, idx: 0 | 1, ctx: CodegenContext): string {
  // A slice in memory: load the one part.
  const place = memoryPlace(expr.object, ctx)
  if (place) return `(i32.load${atOffset(place.offset + idx * 4)} ${place.base()})`
  const full = idx === 0 ? exprToWat(expr.object, ctx) : elementsToWat(expr.object, ctx)
  const parts = trySplitMultiValue(full, 2)
  if (parts && isDroppable(parts[1 - idx])) return parts[idx]
  // A slice that comes off the stack (a call, a ?? fallback), or whose
  // other part has to run: drop the part we don't want. For .len, ptr
  // sits under it, so park len first.
  if (idx === 0) return `(block (result i32) ${full} (drop))`
  const tmp = `$__len_${scratchId(expr.span.start)}`
  return `(block (result i32) ${full} (local.set ${tmp}) (drop) (local.get ${tmp}))`
}

function memberToWat(expr: AST.MemberExpr, ctx: CodegenContext): string {
  const member = expr.member
  if (member.kind === 'field' || member.kind === 'index') {
    // Struct field access: flatten to local.get with field suffix
    // Supports chained access: r.origin.x → local.get $r_origin_x
    const regs = registersOf(expr, ctx)
    if (regs) return registersToWat(regs, expr.span.start)
    const picked = memberOfStackValue(expr, ctx)
    if (picked !== null) return picked
  }

  if (member.kind === 'field') {
    // Get the type of the object to check for indexed/pointer-to-indexed
    const objType = lookupExprType(expr.object, ctx)

    const fixedLength = (type: ResolvedType, size: number) => {
      const runs = unread(expr.object, type, ctx)
      const length = `(i32.const ${size})`
      return runs === '' ? length : `(block (result i32) ${runs} ${length})`
    }

    // Handle .ptr, .len on slice types
    if (objType?.kind === 'slice') {
      if (member.name === 'ptr' || member.name === 'len') {
        return slicePartToWat(expr, member.name === 'ptr' ? 0 : 1, ctx)
      }
    }

    // Handle .ptr, .len on array types
    if (objType?.kind === 'array') {
      if (member.name === 'ptr') {
        // For array, return the array pointer itself
        return exprToWat(expr.object, ctx)
      }
      if (member.name === 'len') {
        // For fixed array, length is compile-time constant from sizes
        const size = objType.sizes?.[0]
        if (typeof size === 'number') {
          return fixedLength(objType, size)
        }
        throw new Error('Array length must be compile-time known')
      }
    }

    // Handle .ptr, .len on pointer-to-slice types
    if (objType?.kind === 'pointer' && objType.pointee.kind === 'slice') {
      if (member.name === 'ptr') {
        // For pointer-to-slice, .ptr loads the pointer field from memory
        return `(i32.load ${exprToWat(expr.object, ctx)})`
      }
      if (member.name === 'len') {
        // For pointer-to-slice, .len loads the length field (offset +4)
        return `(i32.load offset=4 ${exprToWat(expr.object, ctx)})`
      }
    }

    // Handle .ptr, .len on pointer-to-array types
    if (objType?.kind === 'pointer' && unwrap(objType.pointee).kind === 'array') {
      const arrayType = unwrap(objType.pointee) as RT.ArrayRT
      if (member.name === 'ptr') {
        // For pointer-to-array, .ptr is just the pointer value itself
        return exprToWat(expr.object, ctx)
      }
      if (member.name === 'len') {
        // For fixed array, length is compile-time constant
        const size = arrayType.sizes?.[0]
        if (typeof size === 'number') {
          return fixedLength(objType, size)
        }
        throw new Error('Array length must be compile-time known')
      }
    }
  }

  if (member.kind === 'field' || member.kind === 'index') {
    // A member of a struct in memory (iovecs[0].len, p.x through a pointer,
    // xs[i].b.c): load it from its offset.
    const place = memoryPlace(expr, ctx)
    const type = place && lookupExprType(expr, ctx)
    if (place && type) return loadFromMemory(type, place.base(), ctx, place.offset)
    return exprToWat(expr.object, ctx)
  }

  if (member.kind === 'deref') {
    // Pointer dereference: .* - load from memory
    const ptr = exprToWat(expr.object, ctx)
    const type = lookupExprType(expr, ctx)
    if (!type) {
      throw new Error(`Missing type for pointer dereference at offset ${expr.span.start}`)
    }
    return loadFromMemory(type, ptr, ctx)
  }

  if (member.kind === 'type') {
    // Type pun: ptr.u64 → reinterprets the pointer, no load
    // The result is a many-pointer [*]T — actual loads happen at index/deref.
    // A view on a slice is the view of its pointer.
    return viewToWat(expr.object, lookupExprType(expr, ctx), ctx)
  }

  return exprToWat(expr.object, ctx)
}

// Words that are WAT, as ranges.ts computes with them
const WAT: Words<string> = {
  num: (n) => `(i32.const ${n & 0xffffffffn})`,
  last: '(i32.const -1)',
  known: (wat) => {
    const n = /^\(i32\.const (\d+)\)$/.exec(wat)?.[1]
    return n === undefined ? null : BigInt(n)
  },
  same: (a, b) => a === b,
  add: (a, b) => `(i32.add ${a} ${b})`,
  sub: (a, b) => `(i32.sub ${a} ${b})`,
  mul: (a, b) => `(i32.mul ${a} ${b})`,
  div: (a, b) => `(i32.div_u ${a} ${b})`,
  scale: (a, by, per) => `(i32.wrap_i64 (i64.div_u (i64.mul (i64.extend_i32_u ${a}) (i64.const ${by})) (i64.const ${per})))`,
  and: (a, b) => `(i32.and ${a} ${b})`,
  or: (a, b) => `(i32.or ${a} ${b})`,
  le: (a, b) => `(i32.le_u ${a} ${b})`,
  eqz: (a) => `(i32.eqz ${a})`,
  select: (yes, no, test) => `(select ${yes} ${no} ${test})`,
}

// A type view, p.u32 or view(T, p), of `object`: the same address, and for
// a slice its length in the view's elements, rounded down: s.u32 of a []u8
// of 7 has one.
function viewToWat(object: AST.Expr, view: ResolvedType | undefined, ctx: CodegenContext): string {
  const viewed = lookupExprType(object, ctx)
  const source = viewed && RT.unwrap(viewed)
  const target = view && RT.unwrap(view)
  const full = exprToWat(object, ctx)
  if (source?.kind !== 'slice' || target?.kind !== 'slice') return full
  const [from, to] = [byteSize(source.element), byteSize(target.element)]
  if (!from || !to) throw new Error(`no view of ${RT.typeToString(viewed!)} as ${RT.typeToString(view!)}`)
  if (from === to) return full
  const len = scratchLocal(ctx, 'i32')
  const count = viewCount(WAT, `(local.get ${len})`, from, to)
  return `(block (result i32 i32) ${full} (local.set ${len}) ${count})`
}

// The address of the element of `object` at `index`
function indexedAddress(object: AST.Expr, base: string, index: string, ctx: CodegenContext): string {
  const held = lookupExprType(object, ctx)
  return elementAt(WAT, base, index, (held && strideOf(held)) ?? 1)
}

function indexToWat(expr: AST.IndexExpr, ctx: CodegenContext): string {
  // Value array [N]T: index with comptime constant → local.get
  const regs = registersOf(expr, ctx)
  if (regs) return registersToWat(regs, expr.span.start)
  const picked = memberOfStackValue(expr, ctx)
  if (picked !== null) return picked

  // Get result type
  const type = lookupExprType(expr, ctx)
  if (!type) {
    throw new Error(`Missing type for index expression at offset ${expr.span.start}`)
  }
  if (ctx.unproven.has(expr)) return checkedIndexToWat(expr, type, ctx)
  const place = memoryPlace(expr, ctx)
  if (!place) throw new Error(`Cannot index this expression at offset ${expr.span.start}`)
  return loadFromMemory(type, place.base(), ctx, place.offset)
}

// xs[i] with an index not known to be in range, on a slice or a *[N]T of
// pointers or slices: the element, an optional, is none (0) when i is out of
// range.
function checkedIndexToWat(expr: AST.IndexExpr, type: ResolvedType, ctx: CodegenContext): string {
  const at = checkedIndex(expr.object, expr.index, () => scratchLocal(ctx, 'i32'), ctx)
  const u = unwrap(lookupExprType(expr.object, ctx) ?? type)
  if (!at) throw new Error(`Cannot check this index at offset ${expr.span.start}`)
  const { setup, fits } = at
  const results = typeToWasm(type).join(' ')
  const offset = indexedAddress(expr.object, at.ptr, at.idx, ctx)
  // The element as it lies there, made the optional the index reads
  const pointee = u.kind === 'pointer' ? unwrap(u.pointee) : null
  const element = u.kind === 'slice' ? u.element : pointee?.kind === 'array' ? pointee.element : type
  const loaded = emitConversion(loadFromMemory(element, offset, ctx), element, type, ctx)
  const value = `(if (result ${results}) ${fits} (then ${loaded}) (else ${noneOf(type)}))`
  return setup.length === 0 ? value : `(block (result ${results})\n${setup.join('\n')}\n${value})`
}

// items[start..end]: (ptr + start * stride, end - start). Parts that are
// locals or constants are used directly, so a proven range stays two plain
// values; anything else goes through a scratch local, evaluated once. An
// optional result (?[]T) is none, (0, 0), unless start <= end <= length,
// and is the only range whose address is chosen (rangeOf).
function sliceToWat(expr: AST.SliceExpr, ctx: CodegenContext): string {
  const resultType = lookupExprType(expr, ctx)
  const range = rangeParts(expr, ctx)
  const { setup, count } = range
  const slice = rangeSlice(range, count, resultType?.kind === 'slice' && !!resultType.optional)
  const value = slice.test ? `(if (result i32 i32) ${slice.test} (then ${slice.ptr} ${count}) (else (i32.const 0) (i32.const 0)))` : `${slice.ptr} ${count}`
  if (setup.length === 0) return value
  return `(block (result i32 i32)\n${setup.join('\n')}\n${value})`
}

// The parts of a range items[start..end]: what evaluates the object and
// the bounds, in order (N16), each read where it stands or, where it is
// more than a plain read or a part after it (or `later`, code that runs
// after the range) sets a local it reads, through a named scratch local;
// the address of its first element and how many it has (and that number,
// where both bounds are constants); and the test that start <= end <=
// length, null for a many-pointer, which has no length.
interface RangeParts extends ReturnType<typeof rangeOf<string>> {
  setup: string[]
  ptr: string
  len: string | null
  start: string
  end: string
  count: string
  known: number | null
}

function rangeParts(expr: AST.SliceExpr, ctx: CodegenContext, later: string[] = []): RangeParts {
  const resultType = lookupExprType(expr, ctx)
  const objType = lookupExprType(expr.object, ctx)
  if (resultType?.kind !== 'slice' || !objType) throw new Error(`Missing types for range at offset ${expr.span.start}`)
  const u = unwrap(objType)
  const stride = byteSize(resultType.element) ?? 1
  const uid = scratchId(expr.span.start)
  const setup: string[] = []
  const simple = (wat: string) => /^\((local\.get \$[\w-]+|i32\.const -?\d+)\)$/.test(wat)
  const obj = exprToWat(expr.object, ctx)
  const startWat = expr.start ? exprToWat(expr.start, ctx) : null
  const endGiven = expr.end ? exprToWat(expr.end, ctx) : null
  const after = (...wats: (string | null)[]) => [...wats.filter((w): w is string => w !== null), ...later]
  const keep = (wat: string, name: string, rest: string[]): string => {
    if (simple(wat) && !rest.some((w) => setsLocalOf(w, wat))) return wat
    setup.push(`(local.set $__sl_${name}_${uid} ${wat})`)
    return `(local.get $__sl_${name}_${uid})`
  }

  let ptr: string
  let len: string | null
  if (u.kind === 'slice') {
    const parts = trySplitMultiValue(obj, 2)
    if (parts) {
      ptr = keep(parts[0], 'p', after(parts[1], startWat, endGiven))
      len = keep(parts[1], 'n', after(startWat, endGiven))
    } else {
      setup.push(obj, `(local.set $__sl_n_${uid})`, `(local.set $__sl_p_${uid})`)
      ptr = `(local.get $__sl_p_${uid})`
      len = `(local.get $__sl_n_${uid})`
    }
  } else {
    ptr = keep(obj, 'p', after(startWat, endGiven))
    const pointee = u.kind === 'pointer' ? unwrap(u.pointee) : null
    const size = pointee?.kind === 'array' && typeof pointee.sizes?.[0] === 'number' ? pointee.sizes[0] : null
    len = size !== null ? `(i32.const ${size})` : null
  }
  const start = startWat ? keep(startWat, 'a', after(endGiven)) : '(i32.const 0)'
  const endWat = endGiven ?? len
  if (!endWat) throw new Error('a range on a many-pointer needs an end')
  // An end that is the start plus a count, `p[at..at + n]`, has that count,
  // as wrapping arithmetic gives it: the count is what is computed, and the
  // end is the sum where a test reads it.
  const sum = startWat !== null && start === startWat && endGiven?.startsWith('(i32.add ') ? trySplitMultiValue(endGiven.slice(9, -1), 2) : null
  const added = sum && (sum[0] === start ? sum[1] : sum[1] === start && !setsLocalOf(sum[0], start) ? sum[0] : null)
  if (added) {
    const n = keep(added, 'b', after())
    return finishRange(expr, ctx, { setup, ptr, len, start, end: `(i32.add ${start} ${n})`, count: n, stride })
  }
  const end = keep(endWat, 'b', after())
  return finishRange(expr, ctx, { setup, ptr, len, start, end, count: rangeCount(WAT, start, end), stride })
}

// The rest of rangeParts, from its parts read where they are.
function finishRange(expr: AST.SliceExpr, ctx: CodegenContext, parts: { setup: string[]; ptr: string; len: string | null; start: string; end: string; count: string; stride: number }): RangeParts {
  const { len, start, end } = parts
  const [a, b] = [WAT.known(start), WAT.known(end)]
  const range = rangeOf(WAT, parts)
  const known = a !== null && b !== null && b >= a ? Number(b - a) : null
  return { ...parts, ...range, known }
}

// dst[a..b] = v (fill) or dst[a..b] = src (copy), as memory.fill/memory.copy.
// Both sides are evaluated first. A range not proven to fit (its type is an
// optional) is tested then, and so are the lengths of a copy not known to
// be equal (lengthChecked): any that fails traps before anything is
// written. A copy is memory.copy, which copies overlapping bytes as if
// through a buffer.
function rangeAssignToWat(target: AST.SliceExpr, value: AST.Expr, ctx: CodegenContext): string {
  const dstType = lookupExprType(target, ctx)
  if (dstType?.kind !== 'slice') throw new Error(`Missing type for range at offset ${target.span.start}`)
  const cell = dstType.element
  const stride = byteSize(cell) ?? 1
  const uid = scratchId(target.span.start)
  const p = `$__bulk_p_${uid}`
  const n = `$__bulk_n_${uid}`
  const valueType = lookupExprType(value, ctx)
  const vu = valueType ? unwrap(valueType) : null
  const copy = !ctx.fills.has(target)
  const lengthChecked = ctx.lengthChecked.has(target)
  // The source is evaluated after the range: what it does to a local the
  // range reads is not seen by the range. A range copied from is taken
  // apart, to be tested where it is not proven to fit.
  const from = ungroup(value)
  const fromType = lookupExprType(from, ctx)
  const srcRange = copy && from.kind === 'SliceExpr' ? rangeParts(from, ctx) : null
  // An array that is copied as it lies in memory
  const elements = copy && vu?.kind === 'array' ? RT.array(cell, [vu.sizes?.[0] ?? 0]) : null
  const lies = elements && copiedFrom(elements, value, ctx)
  const src = lies ? lies.place.base() : copy && !srcRange ? exprToWat(value, ctx) : ''
  const dst = rangeParts(target, ctx, srcRange ? [...srcRange.setup, srcRange.at, srcRange.count] : copy ? [src] : [])
  const checks: string[] = []
  const fitTest = (fits: string | null) => fits !== null && fits !== '(i32.const 1)'
  if (dstType.optional && fitTest(dst.fits)) checks.push(dst.fits!)
  // The address and the count, where the range is written: the range's
  // own, each a local or a constant that nothing evaluated after the range
  // sets (`later`), or else copies, which the fill loop steps.
  let at = `(local.get ${p})`
  let count = `(local.get ${n})`
  // An address is read once, by the fill or copy, after the tests: one
  // computed with no effects is computed there, where what runs before it
  // changes nothing it reads.
  const moved = (wat: string, later: string[]) => isDroppable(wat) && !later.some((w) => changes(w, wat))
  const direct = (later: string[]) => {
    const kept = (wat: string) => isSimple(wat) && !later.some((w) => setsLocalOf(w, wat))
    if (kept(dst.at) || moved(dst.at, later)) at = dst.at
    if (kept(dst.count)) count = dst.count
  }
  const bytes = () => {
    // A constant count is a constant number of bytes, where that fits (a
    // count that doesn't is tested, and traps first)
    const known = /^\(i32\.const (\d+)\)$/.exec(count)?.[1]
    if (known !== undefined && Number(known) * stride <= 0xffffffff) return `(i32.const ${Number(known) * stride})`
    return stride === 1 ? count : `(i32.mul ${count} (i32.const ${stride}))`
  }
  const setDst = () => [
    ...dst.setup,
    ...(at === dst.at ? [] : [`(local.set ${p} ${dst.at})`]),
    ...(count === dst.count ? [] : [`(local.set ${n} ${dst.count})`]),
  ].join('\n')
  // What is tested when it runs: the bytes of a count of wider elements
  // too, which must not pass 32 bits (§5.18), unless the checker knows that
  // they don't (countFits).
  const limit = Math.floor(0xffffffff / stride)
  let wide = stride > 1 && !ctx.countFits.has(target)
  // (elements of 2^k bytes: below 2^(32 - k), so no bit from there up is set)
  const shift = 32 - Math.log2(stride)
  const bytesFit = () => (Number.isInteger(shift) ? `(i32.eqz (i32.shr_u ${count} (i32.const ${shift})))` : `(i32.eqz (i32.gt_u ${count} (i32.const ${limit})))`)
  const tests = () => (wide ? [...checks, bytesFit()] : checks)
  const all = () => tests().reduce((a, c) => `(i32.and ${a} ${c})`)
  const trap = () => {
    if (tests().length === 0) return ''
    const fails = /^\(i32\.eqz (.*)\)$/s.exec(all())?.[1] ?? `(i32.eqz ${all()})`
    return `\n(if ${fails} (then (unreachable)))`
  }

  if (copy) {
    direct(srcRange ? [...srcRange.setup, srcRange.at, srcRange.count] : [src])
    // An array in memory is copied as any value there is, and one held in
    // registers is stored, element by element, from where it is held, once
    // the tests have passed.
    if (elements && vu?.kind === 'array') {
      // As many elements as the array has: no bytes counted.
      wide = false
      if (lengthChecked) checks.push(`(i32.eq ${count} (i32.const ${vu.sizes?.[0] ?? 0}))`)
      if (lies) {
        const to = { base: () => at, offset: 0 }
        if (tests().length === 0) return `${setDst()}\n${copyBytes(elements, to, lies, ctx)}`
        const sp = scratchLocal(ctx, 'i32')
        const held = { base: () => `(local.get ${sp})`, offset: lies.place.offset }
        return `${setDst()}\n(local.set ${sp} ${src})${trap()}\n${copyBytes(elements, to, { ...lies, place: held }, ctx)}`
      }
      if (tests().length === 0) return `${setDst()}\n${storeToMemory(vu, `${at}`, src, ctx)}`
      const temps = typeToWasm(vu).map((type) => scratchLocal(ctx, type))
      return `${setDst()}\n${setLocals(temps, src)}${trap()}\n${storeToMemory(vu, `${at}`, temps.map((t) => `(local.get ${t})`).join(' '), ctx)}`
    }
    // The source's address and count, read where they are used where each
    // is a local or a constant that what comes after it does not set, and
    // else held. The lengths are compared where they could differ.
    const source = (first: string, n: string) => {
      const kept = (wat: string, after: string) => isSimple(wat) && !setsLocalOf(after, wat)
      const sp = kept(first, n) || moved(first, [n]) ? first : scratchLocal(ctx, 'i32')
      const sn = !lengthChecked || kept(n, '') ? n : scratchLocal(ctx, 'i32')
      const read = (local: string) => (local.startsWith('$') ? `(local.get ${local})` : local)
      if (lengthChecked && read(sn) !== count) checks.push(`(i32.eq ${count} ${read(sn)})`)
      return { sp: read(sp), spSet: sp.startsWith('$') ? sp : null, snSet: sn.startsWith('$') ? sn : null }
    }
    if (srcRange) {
      if (fromType?.kind === 'slice' && fromType.optional && fitTest(srcRange.fits)) checks.push(srcRange.fits!)
      const s = source(srcRange.at, srcRange.count)
      const setSrc = [...srcRange.setup, ...(s.spSet ? [`(local.set ${s.spSet} ${srcRange.at})`] : []), ...(s.snSet ? [`(local.set ${s.snSet} ${srcRange.count})`] : [])].join('\n')
      return `${setDst()}${setSrc ? `\n${setSrc}` : ''}${trap()}\n(memory.copy ${at} ${s.sp} ${bytes()})`
    }
    // A slice's pointer, or a pointer to an array (of the range's length,
    // or of one compared with it)
    if (vu?.kind === 'slice' && lengthChecked) {
      const parts = trySplitMultiValue(src, 2)
      if (parts) {
        const s = source(parts[0], parts[1])
        const setSrc = [...(s.spSet ? [`(local.set ${s.spSet} ${parts[0]})`] : []), ...(s.snSet ? [`(local.set ${s.snSet} ${parts[1]})`] : [])].join('\n')
        return `${setDst()}${setSrc ? `\n${setSrc}` : ''}${trap()}\n(memory.copy ${at} ${s.sp} ${bytes()})`
      }
      const sp = scratchLocal(ctx, 'i32')
      const sn = scratchLocal(ctx, 'i32')
      checks.push(`(i32.eq ${count} (local.get ${sn}))`)
      return `${setDst()}\n${setLocals([sp, sn], src)}${trap()}\n(memory.copy ${at} (local.get ${sp}) ${bytes()})`
    }
    const srcPtr = vu?.kind === 'slice' ? slicePointer(src) : src
    if (lengthChecked) checks.push(`(i32.eq ${count} (i32.const ${(vu && RT.arrayLength(vu)) ?? 0}))`)
    if (tests().length === 0) return `${setDst()}\n(memory.copy ${at} ${srcPtr} ${bytes()})`
    const sp = scratchLocal(ctx, 'i32')
    return `${setDst()}\n(local.set ${sp} ${srcPtr})${trap()}\n(memory.copy ${at} (local.get ${sp}) ${bytes()})`
  }

  // A fill: the range, then the value, computed once, both before the
  // range is tested. Where the value can change what the test reads, whether
  // it fits is computed with the range, and trapped on after.
  const tested = (set: string) => {
    if (tests().length === 0 || !set) return `${setDst()}${trap()}\n${set}`
    if (!changes(set, all()) && !readsMemory(all())) return `${setDst()}\n${set}${trap()}`
    const ok = scratchLocal(ctx, 'i32')
    return `${setDst()}\n(local.set ${ok} ${all()})\n${set}\n(if (i32.eqz (local.get ${ok})) (then (unreachable)))`
  }
  // The loop written by hand. Of a constant count it has a pass at least, and
  // an element of one value is stored at an index; else a pointer steps from
  // one element to the next, and what is left is counted down.
  const fill = (set: string, store: (at: string) => string) => {
    const passes = /^\(i32\.const (\d+)\)$/.exec(dst.count)?.[1]
    const next = `$__fill_next_${uid}`
    if (passes === '0') return tested(set)
    if (passes !== undefined && typeToWasm(cell).length === 1) {
      if (isSimple(dst.at) && !setsLocalOf(set, dst.at)) at = dst.at
      count = dst.count
      return `${tested(set)}
(local.set ${n} (i32.const 0))
(loop ${next}
  ${store(`(i32.add ${at} (i32.mul (local.get ${n}) (i32.const ${stride})))`)}
  (br_if ${next} (i32.lt_u (local.tee ${n} (i32.add (local.get ${n}) (i32.const 1))) ${count})))`
    }
    // (the address and the count are stepped where the range holds them, if
    // in locals of its own)
    const own = (wat: string) => /^\(local\.get (\$__sl_\w+)\)$/.exec(wat)?.[1]
    const [to, left] = [own(dst.at) ?? p, own(dst.count) ?? n]
    if (to !== p) at = dst.at
    if (left !== n) count = dst.count
    const loop = `(loop ${next}
    ${store(`(local.get ${to})`)}
    (local.set ${to} (i32.add (local.get ${to}) (i32.const ${stride})))
    (br_if ${next} (local.tee ${left} (i32.sub (local.get ${left}) (i32.const 1)))))`
    return `${tested(set)}\n${passes === undefined ? `(if (local.get ${left}) (then\n  ${loop}))` : loop}`
  }

  // An element that holds an enum is stored as an assignment stores it, from
  // what is computed once before the loop: the values of the parts of a value
  // written as variants (its tags are constants), or all the registers of any
  // other value. One whose parts are all zero is a memory.fill, as below.
  if (RT.enumIn(cell)) {
    const fixed = fixedParts(cell, value, 0, ctx)
    if (fixed?.every((part) => ZERO.test(part.value))) {
      direct([])
      return `${setDst()}${trap()}\n(memory.fill ${at} (i32.const 0) ${bytes()})`
    }
    if (fixed) {
      const sets: string[] = []
      const held = fixed.map((part) => {
        if (CONSTANT.test(part.value) || isSimple(part.value)) return part
        const t = scratchLocal(ctx, typeToWasmSingle(part.type))
        sets.push(`${part.value}\n(local.set ${t})`)
        return { ...part, value: `(local.get ${t})` }
      })
      return fill(sets.join('\n'), (at) => storeParts(held, at, ctx))
    }
    const v = exprToWat(value, ctx)
    const temps = typeToWasm(cell).map((type) => scratchLocal(ctx, type))
    const set = [v, ...[...temps].reverse().map((t) => `(local.set ${t})`)].join('\n')
    return fill(set, (at) => storeRegsAt(cell, at, 0, temps.map((t) => `(local.get ${t})`), { next: 0 }, ctx))
  }

  const v = exprToWat(value, ctx)
  const wasm = typeToWasm(cell)
  // Zeros: every value the element is held in is a constant 0 (a struct, a
  // wide integer or a none all of zeros, too).
  const parts = wasm.length === 1 ? [v] : trySplitMultiValue(v, wasm.length)
  const isZero = !!parts && parts.every((part) => ZERO.test(part))
  // All ones: every value an integer of all ones, of its whole width in
  // memory (a float of all ones is a NaN, never a constant written)
  const words = RT.memoryParts(cell)
  const ONES: Record<string, string[]> = { i32: ['-1', '4294967295'], i64: ['-1', '18446744073709551615'] }
  const isOnes = !!parts && !!words && parts.length === words.length && parts.every((part, i) =>
    (ONES[wasm[i]] ?? []).some((n) => part === `(${wasm[i]}.const ${n})`) && byteSize(words[i].type) === (wasm[i] === 'i64' ? 8 : 4))
  // (the padding of an element, an extern struct's, is written with it)
  const dense = RT.sameInMemory(cell, cell)
  if ((wasm.length === 1 && stride === 1) || (dense && (isZero || isOnes))) {
    // Bytes, or zeros or ones of any width: one memory.fill. A value
    // computed is held while the range is tested.
    direct([v])
    if (tests().length === 0 || isZero || isOnes || CONSTANT.test(v)) return `${setDst()}${trap()}\n(memory.fill ${at} ${isZero ? '(i32.const 0)' : isOnes ? '(i32.const 255)' : v} ${bytes()})`
    const t = scratchLocal(ctx, 'i32')
    return `${tested(`(local.set ${t} ${v})`)}\n(memory.fill ${at} (local.get ${t}) ${bytes()})`
  }
  // Wider elements, and elements of several values (a struct, a slice, a
  // wide integer): the value is computed once, and stored into each one.
  // (read where it is stored, if each part is a constant or a local)
  const temps = parts?.every((part) => isSimple(part) || CONSTANT.test(part)) ? null : wasm.length === 1 ? [`$__bulk_v_${uid}`] : wasm.map((type) => scratchLocal(ctx, type))
  const set = temps ? [v, ...[...temps].reverse().map((t) => `(local.set ${t})`)].join('\n') : ''
  const held = temps ? temps.map((t) => `(local.get ${t})`).join(' ') : v
  return fill(set, (at) => storeToMemory(cell, at, held, ctx))
}

// &items[i]: the element's address. For an optional result (?*T, when the
// index isn't known to be in range) it's none when i is out of range.
function addressOfIndexToWat(expr: AST.UnaryExpr, target: AST.IndexExpr, ctx: CodegenContext): string | null {
  const place = addressOfIndex(expr, target, ctx)
  if (!place) return null
  const { setup, fits, address } = place
  const wat = fits ? `(if (result i32) ${fits} (then ${address}) (else (i32.const 0)))` : address
  return setup ? `(block (result i32) ${setup}${wat})` : wat
}

// The same by its parts: what runs first, whether the index is in range (null
// where that is known), and the address, read after the test.
interface ElementAddress {
  setup: string
  fits: string | null
  address: string
}

function addressOfIndex(expr: AST.UnaryExpr, target: AST.IndexExpr, ctx: CodegenContext): ElementAddress | null {
  const resultType = lookupExprType(expr, ctx)
  const objType = lookupExprType(target.object, ctx)
  if (resultType?.kind !== 'pointer' || !objType) return null
  if (resultType.optional) {
    const at = checkedIndex(target.object, target.index, namedParts('addr', scratchId(expr.span.start)), ctx)
    return at && { setup: at.setup.map((wat) => `${wat} `).join(''), fits: at.fits, address: indexedAddress(target.object, at.ptr, at.idx, ctx) }
  }
  // An index in range, or one of a many-pointer, which has no length
  const u = unwrap(objType)
  if (u.kind !== 'slice' && !(u.kind === 'pointer' && unwrap(u.pointee).kind === 'array')) return null
  let base = exprToWat(target.object, ctx)
  let setup = ''
  if (u.kind === 'slice') {
    const parts = trySplitMultiValue(base, 2)
    if (parts) {
      // The length isn't used, but still runs if it could trap or has effects.
      base = isDroppable(parts[1]) ? parts[0] : `(block (result i32) ${parts[0]} ${parts[1]} (drop))`
    } else {
      // A slice that is computed (a call, a ??) is evaluated once, first (#68)
      const ptr = scratchLocal(ctx, 'i32')
      setup = `${base} (drop) (local.set ${ptr}) `
      base = `(local.get ${ptr})`
    }
  }
  return { setup, fits: null, address: indexedAddress(target.object, base, exprToWat(target.index, ctx), ctx) }
}

// How an element of a terminated *[!]T is read to see whether it is its
// end: one integer of its width (an integer or a pointer, 1, 2, 4 or 8
// bytes), and the test that it is zero.
function terminator(objType: ResolvedType): { load: string; zero: string; width: number } {
  const framed = RT.framedArray(objType)
  if (!framed) throw new Error(`no end to scan for in ${RT.typeToString(objType)}`)
  const width = byteSize(framed.element)
  const load = width === 1 ? 'i32.load8_u' : width === 2 ? 'i32.load16_u' : width === 4 ? 'i32.load' : width === 8 ? 'i64.load' : null
  if (!load || width === null) throw new Error(`cannot scan for the end of ${RT.typeToString(objType)}`)
  return { load, zero: width === 8 ? 'i64.eqz' : 'i32.eqz', width }
}

// The length of a terminated *[!]T: how many elements come before the first
// one that is zero, as the data packer ends it (cstr_len). `ptr` is
// evaluated once.
function scannedLength(ptr: string, objType: ResolvedType, ctx: CodegenContext): string {
  const { load, zero, width } = terminator(objType)
  const at = scratchLocal(ctx, 'i32')
  const n = scratchLocal(ctx, 'i32')
  const label = `$__scan${at.slice(1)}`
  const element = width === 1 ? `(i32.add (local.get ${at}) (local.get ${n}))` : `(i32.add (local.get ${at}) (i32.mul (local.get ${n}) (i32.const ${width})))`
  return `(block (result i32) (local.set ${at} ${ptr}) (local.set ${n} (i32.const 0)) (block ${label} (loop ${label}_next (br_if ${label} (${zero} (${load} ${element}))) (local.set ${n} (i32.add (local.get ${n}) (i32.const 1))) (br ${label}_next))) (local.get ${n}))`
}

// The value of a constant index or count: a literal as written, or what the
// checker worked out for a constant expression (v[1 + 1], [0; k]).
function evalComptimeIndex(expr: AST.Expr, ctx: CodegenContext): number | null {
  if (expr.kind === 'LiteralExpr' && expr.value.kind === 'int') {
    return Number(expr.value.value)
  }
  const constant = ctx.constants.get(expr)
  if (constant?.kind === 'int') return Number(constant.value)
  if (expr.kind === 'AnnotationExpr') return evalComptimeIndex(expr.expr, ctx)
  return null
}

// How many times a repeat literal repeats its value.
function repeatCount(expr: AST.RepeatExpr, ctx: CodegenContext): number | null {
  return evalComptimeIndex(expr.count, ctx)
}

// Whether the elements an index expression reads are optionals themselves
// (in a []?*T): then if let and ?? check the element as well as the index,
// as for any optional, reading it none when the index is out of range. An
// array value ([3]?*T, also a field of a struct in memory) is indexed only by
// a constant in range, so only its element is checked.
function holdsOptionals(expr: AST.IndexExpr, ctx: CodegenContext): boolean {
  const objType = lookupExprType(expr.object, ctx)
  const u = objType && unwrap(objType)
  const pointee = u?.kind === 'pointer' ? unwrap(u.pointee) : null
  const element = u?.kind === 'slice' || u?.kind === 'array' ? u.element : pointee?.kind === 'array' ? pointee.element : null
  return element !== null && RT.isOptional(unwrap(element))
}

// Whether what `if let` or `??` is given always has a value: it is no
// optional, and is not an index still to be checked. A plain pointer or slice
// and an element at a proven index are so.
function alwaysPresent(expr: AST.Expr, ctx: CodegenContext): boolean {
  const type = lookupExprType(expr, ctx)
  if (!type || RT.isOptional(type)) return false
  const e = ungroup(expr)
  return e.kind !== 'IndexExpr' || ctx.proven.has(e)
}

// A range that is none where it doesn't fit, as what reads it there and then
// tests it (`if let`, `??`, `== none`): whether it fits is whether it is
// there, with its address never asked.
function testedRange(expr: AST.Expr, ctx: CodegenContext): (RangeParts & { fits: string }) | null {
  const range = ungroup(expr)
  const type = range.kind === 'SliceExpr' ? lookupExprType(range, ctx) : undefined
  if (range.kind !== 'SliceExpr' || type?.kind !== 'slice' || !type.optional) return null
  const parts = rangeParts(range, ctx)
  return parts.fits === null ? null : { ...parts, fits: parts.fits }
}

// An element's address that is none where its index is out of range, read and
// tested in one place too: no element is at address 0, so whether the index is
// in range is whether the address is there.
function testedAddress(expr: AST.Expr, ctx: CodegenContext): { setup: string; fits: string; address: string } | null {
  const e = ungroup(expr)
  if (e.kind !== 'UnaryExpr' || e.op !== '&' || e.operand.kind !== 'IndexExpr') return null
  const type = lookupExprType(e, ctx)
  if (!type || !RT.isOptional(type)) return null
  const place = addressOfIndex(e, e.operand, ctx)
  return place?.fits ? { ...place, fits: place.fits } : null
}

// A value with no `??` whose left side is always there: its fallback is
// never used, so the value is its left side's, as if it were written alone.
function withoutFallback(expr: AST.Expr, ctx: CodegenContext): AST.Expr {
  let e = ungroup(expr)
  while (e.kind === 'CoalesceExpr' && alwaysPresent(e.expr, ctx)) e = ungroup(e.expr)
  return e
}

// A slice of which only the elements and their number are read, as a loop
// reads one: where an empty one starts is never seen (emptySeen), so none
// of the addresses a range chooses for one is chosen.
function elementsToWat(expr: AST.Expr, ctx: CodegenContext): string {
  const { setup, pair } = elementsOf(expr, ctx)
  return setup.length === 0 ? pair : `(block (result i32 i32)\n${setup.join('\n')}\n${pair})`
}

// The same, with what is computed first apart, and the range where the slice
// is one, or is one where it fits and else has no elements (`tested`).
function elementsOf(expr: AST.Expr, ctx: CodegenContext): { setup: string[]; pair: string; range?: RangeParts; tested: boolean } {
  const e = withoutFallback(expr, ctx)
  const type = lookupExprType(e, ctx)
  if (e.kind === 'SliceExpr' && type?.kind === 'slice' && !type.optional) {
    const range = rangeParts(e, ctx)
    return { setup: range.setup, pair: `${range.at} ${range.count}`, range, tested: false }
  }
  const range = e.kind === 'CoalesceExpr' ? testedRange(e.expr, ctx) : null
  if (e.kind !== 'CoalesceExpr' || !range) return { setup: [], pair: exprToWat(e, ctx), tested: false }
  const { setup, at, count, fits } = range
  const fallback = elementsToWat(e.fallback, ctx)
  const other = trySplitMultiValue(fallback, 2)
  // A fallback of no elements, whatever its address: a length of 0, or that
  // of the slice itself, which xs[1..] doesn't fit only where it has none
  const none = other && isDroppable(other[0]) &&
    (WAT.known(other[1]) === 0n || (WAT.known(range.start) === 1n && other[1] === range.len && range.end === range.len))
  return none
    ? { setup, pair: `${at} (select ${count} (i32.const 0) ${fits})`, range, tested: true }
    : { setup, pair: `(if (result i32 i32) ${fits} (then ${at} ${count}) (else ${fallback}))`, tested: false }
}

// What a part of the program reads of the slice a variable holds: nothing,
// only what a loop over it does, its elements (its length, and an index, which
// is tested or proven), or anything, such as where it starts when it is empty.
enum Reads { None, Loops, Elements, All }

// What statements in the variable's scope read of it. Nothing there declares
// its name again (3.3), so the name is the variable, but for what is no
// variable's name: a member, the name of an argument or a field given a value,
// a label, a literal. A name anywhere else reads all of it.
function readsOf(name: string, node: object): Reads {
  if (!mayName(name, node)) return Reads.None
  const n = node as AST.Statement | AST.Expr | AST.Arg | AST.PatternElement
  const is = (e: AST.Expr) => {
    const named = ungroup(e)
    return named.kind === 'IdentExpr' && named.name === name
  }
  let reads = Reads.None
  // The parts of the node that have been looked at
  const seen: unknown[] = []
  if ('kind' in n) {
    const measured = (e: object) => (e as AST.Expr).kind === 'MemberExpr' && (e as AST.MemberExpr).member.kind === 'field' && ((e as AST.MemberExpr).member as { name: string }).name === 'len'
    if (n.kind === 'LiteralExpr') return Reads.None
    if (n.kind === 'ForStmt' && is(n.iterable)) [reads, seen[0]] = [Reads.Loops, n.iterable]
    else if ((n.kind === 'IndexExpr' || (n.kind === 'MemberExpr' && measured(n))) && is(n.object)) [reads, seen[0]] = [Reads.Elements, n.object]
    // A length that is assigned shows elements past the range's, from where
    // it starts
    if (n.kind === 'AssignmentStmt' && measured(n.target) && is((n.target as AST.MemberExpr).object)) return Reads.All
    if (n.kind === 'MemberExpr') seen.push(n.member)
    if ('label' in n) seen.push(n.label)
  }
  for (const key in node) {
    const part = (node as Record<string, unknown>)[key]
    if (part === name) {
      // (f(r: 1) and (r: x) = v name a field, and (r:) the variable)
      if ('kind' in n && ((key === 'name' && n.kind === 'Arg' && n.value) || (key === 'field' && n.kind === 'named'))) continue
      return Reads.All
    }
    if (part && typeof part === 'object' && key !== 'span' && !seen.includes(part)) reads = Math.max(reads, readsOf(name, part))
    if (reads === Reads.All) break
  }
  return reads
}

// Whether a word of a statement is this name: asked of each let of a range
// for the statements after it, so the words of each are kept. Of anything but
// a statement it is not known.
const WORDS = new WeakMap<object, Set<string>>()
function mayName(name: string, node: object): boolean {
  const kind = (node as { kind?: string }).kind
  if (!kind?.endsWith('Stmt') && kind !== 'FuncDecl') return true
  let words = WORDS.get(node)
  if (!words) {
    const found = new Set<string>()
    const walk = (part: object): void => {
      for (const [key, value] of Object.entries(part)) {
        if (typeof value === 'string') found.add(value)
        else if (value && typeof value === 'object' && key !== 'span' && !ArrayBuffer.isView(value)) walk(value)
      }
    }
    walk(node)
    words = found
    WORDS.set(node, found)
  }
  return words.has(name)
}

// Sets a slice variable to a range that fits, as far as what sees it reads
// it: where only loops do, they walk the range itself (forToWat), by its
// parts as they are here, `held` in locals that nothing after sets.
function setToRange(names: string[], range: RangeParts, value: string, reads: Reads, ctx: CodegenContext, { held = true, tested = false } = {}): string {
  const sets = [setRegisters({ names, global: false }, value, true)]
  if (reads === Reads.Loops && walksBounds(range)) {
    const hold = (wat: string) => {
      if (!held || CONSTANT.test(wat)) return wat
      const local = scratchLocal(ctx, 'i32')
      sets.push(`(local.set ${local} ${wat})`)
      return `(local.get ${local})`
    }
    ctx.ranges ??= new WeakMap()
    const [ptr, start, end] = [hold(range.ptr), hold(range.start), hold(range.end)]
    ctx.ranges.set(names, { range: { ...range, ptr, start, end, len: !tested || range.len === null ? null : range.len === range.end ? end : hold(range.len) }, tested })
  }
  return sets.join('\n')
}

// Whether a loop over a range goes from its start to its end: one from 0, or
// of a count that is at hand (w[a..a + n]), is walked as any slice is.
const walksBounds = (range: RangeParts) => WAT.known(range.start) !== 0n && isSimple(range.end)

// Whether such a loop has a pass: its start is not its end, and where the
// range is tested, it fits and is not empty
const isWalked = ({ start, end }: RangeParts) => `(i32.ne ${start} ${end})`
const fitsWalked = ({ start, end, len }: RangeParts) =>
  end === len ? `(i32.lt_u ${start} ${end})` : `(i32.and (i32.lt_u ${start} ${end}) (i32.le_u ${end} ${len}))`

function coalesceToWat(expr: AST.CoalesceExpr, ctx: CodegenContext): string {
  const elemType = ctx.types.get(typeKey(expr.span.start, 'CoalesceBinding'))
  if (!elemType) throw new Error('Missing element type for coalesce')

  const fallbackVal = exprToWat(expr.fallback, ctx)
  const resultTypes = typeToWasm(elemType)
  const resultStr = `(result ${resultTypes.join(' ')})`

  // With nothing to check, the fallback is never used.
  const leftType = lookupExprType(expr.expr, ctx)
  if (alwaysPresent(expr.expr, ctx)) return exprToWat(expr.expr, ctx)

  // A value of several parts that lies in one of two places is loaded once,
  // from the one it is in
  const place = partsUpTo(elemType, 2) > 1 ? coalescedPlace(expr, ctx) : null
  if (place) return loadFromMemory(elemType, place.base(), ctx)

  // Check if this is a bounds-checked index expression
  const index = ungroup(expr.expr)
  if (index.kind === 'IndexExpr' && !holdsOptionals(index, ctx)) {
    const { setup, fits, element } = checkedElement(index, elemType, 'coal', scratchId(expr.span.start), ctx)
    return [...setup, `(if ${resultStr} ${fits} (then ${element}) (else ${fallbackVal}))`].join('\n')
  }

  // A range tested where it is read is the range where it fits, and else the
  // fallback: one test, with nothing held.
  const parts = testedRange(expr.expr, ctx)
  if (parts) {
    return [...parts.setup, `(if ${resultStr} ${parts.fits} (then ${parts.present} ${parts.count}) (else ${fallbackVal}))`].join('\n')
  }

  const element = testedAddress(expr.expr, ctx)
  if (element) return `${element.setup}(if ${resultStr} ${element.fits} (then ${element.address}) (else ${fallbackVal}))`

  // An optional: its value held, then tested (presentToWat)
  const uid = scratchId(expr.span.start)
  const ptrLocal = `__coal_ptr_${uid}`
  const lenLocal = `__coal_len_${uid}`
  const leftWat = exprToWat(expr.expr, ctx)
  const optional = unwrap(leftType ?? elemType)

  if (optional.kind === 'slice') {
    const held = `(local.get $${ptrLocal}) (local.get $${lenLocal})`
    return `${leftWat}\n(local.set $${lenLocal})\n(local.set $${ptrLocal})\n(if ${resultStr} (local.get $${ptrLocal}) (then ${held}) (else ${fallbackVal}))`
  }

  // A ?*T: one i32, none where it is 0
  return `(local.set $${ptrLocal} ${leftWat})\n(if ${resultStr} (local.get $${ptrLocal}) (then (local.get $${ptrLocal})) (else ${fallbackVal}))`
}

// An index tested against a length: what runs first, whether it is in range,
// and the array's address and the index, read once that is known.
interface CheckedIndex {
  setup: string[]
  fits: string
  ptr: string
  idx: string
}

// object[index] with an index not known to be in range; null for a many-
// pointer, which has no length. The object and the index are each evaluated
// once, in that order (N16), whatever the test says. A part is read where it
// is used, the address after the test, where that changes nothing: it has no
// effects and cannot trap (isDroppable, so a load is not left out), and what
// runs before it there sets nothing it reads. Any other is held in a local,
// of `held`'s name.
function checkedIndex(object: AST.Expr, index: AST.Expr, held: (part: 'ptr' | 'len' | 'idx') => string, ctx: CodegenContext): CheckedIndex | null {
  const objType = lookupExprType(object, ctx)
  const u = objType && unwrap(objType)
  const array = u?.kind === 'pointer' ? unwrap(u.pointee) : null
  const size = array?.kind === 'array' ? array.sizes?.[0] : undefined
  if (u?.kind !== 'slice' && typeof size !== 'number') return null
  const indexWat = exprToWat(index, ctx)
  const obj = exprToWat(object, ctx)
  const setup: string[] = []
  const hold = (wat: string, part: 'ptr' | 'len') => {
    const local = held(part)
    setup.push(`(local.set ${local} ${wat})`)
    return `(local.get ${local})`
  }

  const parts = u?.kind === 'slice' ? trySplitMultiValue(obj, 2) : [obj, `(i32.const ${size})`]
  let ptr: string
  let len: string
  if (parts) {
    const [p, l] = parts
    // One in memory is beside its length, so reading that traps where
    // reading it would
    const beside = isSliceInMemory(p, l) && isRepeatable(indexWat)
    ptr = beside || commutes(p, l + indexWat) ? p : hold(p, 'ptr')
    len = commutes(l, indexWat) || commutes(indexWat, l) || (isRepeatable(l) && isRepeatable(indexWat)) ? l : hold(l, 'len')
  } else {
    // A slice that is computed (a call, a ??), on the stack
    const [ptrLocal, lenLocal] = [held('ptr'), held('len')]
    setup.push(obj, `(local.set ${lenLocal})`, `(local.set ${ptrLocal})`)
    ptr = `(local.get ${ptrLocal})`
    len = `(local.get ${lenLocal})`
  }
  // A local or a constant is read again for the address; any other index is
  // set where the test reads it
  if (isSimple(indexWat) && !setsLocalOf(obj, indexWat)) return { setup, fits: `(i32.lt_u ${indexWat} ${len})`, ptr, idx: indexWat }
  const idx = held('idx')
  return { setup, fits: `(i32.lt_u (local.tee ${idx} ${indexWat}) ${len})`, ptr, idx: `(local.get ${idx})` }
}

// The locals of a checked index that are declared for it (collectLocals)
const namedParts = (name: string, uid: number) => (part: string) => `$__${name}_${part}_${uid}`

// The same with the element, where its index is checked where it is read
// (`??`, `if let`).
function checkedElement(expr: AST.IndexExpr, elemType: ResolvedType, name: string, uid: number, ctx: CodegenContext): { setup: string[]; fits: string; element: string } {
  const at = checkedIndex(expr.object, expr.index, namedParts(name, uid), ctx)
  if (!at) throw new Error(`No length to check the index at offset ${expr.span.start} against`)
  return { setup: at.setup, fits: at.fits, element: loadFromMemory(elemType, indexedAddress(expr.object, at.ptr, at.idx, ctx), ctx) }
}

// Whether a slice's two values are read from one place in memory, its address
// and then its length 4 bytes on.
function isSliceInMemory(ptr: string, len: string): boolean {
  const part = (wat: string) => /^\(i32\.load(?: offset=(\d+))? ([\s\S]*)\)$/.exec(wat)
  const [p, l] = [part(ptr), part(len)]
  return !!p && !!l && p[2] === l[2] && Number(l[1] ?? 0) === Number(p[1] ?? 0) + 4 && isRepeatable(p[2])
}

// A branch of an if: what runs before its test (`setup`, empty for none),
// its test, and its `body`, with the names a pattern binds set first. An `if
// let` or `elif let` branch tests its value for having one, or its tag for a
// variant pattern.
interface Arm {
  setup: string
  test: string | null // none for a branch always taken where it is come to
  body: string
  range?: RangeParts // what an `if let` tests, where loops in `body` are all that read it
}

function ifLetArm(arm: AST.IfExpr | AST.ElifBranch, ctx: CodegenContext, hasResult: boolean): Arm {
  const pattern = arm.pattern
  // A variant pattern: the value's tag is tested.
  if (pattern && (pattern.kind === 'variant' || pattern.kind === 'constructor')) {
    const e = enumOf(lookupExprType(arm.condition, ctx))
    const [setup, regs] = enumRegisters(arm.condition, e, ctx)
    const sets = patternBindingsToWat(pattern, e, regs, ctx)
    const thenBody = withPatternBindings(pattern, ctx, () => bodyToWat(arm.thenBranch, ctx, hasResult))
    return { setup, test: variantTest(pattern, regs[0], e, ctx), body: [...sets, thenBody].join(' ') }
  }
  if (!pattern || pattern.kind !== 'binding') {
    throw new Error('Invalid if-let expression')
  }

  const elemType = ctx.types.get(typeKey(arm.condition.span.start, 'IfLetBinding'))
  if (!elemType) throw new Error('Missing element type for if-let')

  // The binding is seen in the then-branch only.
  const found = ctx.bindings?.get(arm)
  if (!found) throw new Error(`Missing local for if-let binding '${pattern.name}'`)
  const bindingNames = found
  // _ binds nothing: the test alone is made, and nothing is loaded
  const discards = pattern.name === '_'
  const branch = () => withBinding(ctx, pattern.name, bindingNames, () => bodyToWat(arm.thenBranch, ctx, hasResult))
  // A range tested where it is read is bound where it fits, and one that is
  // proven always, with no test
  const condition = withoutFallback(arm.condition, ctx)
  const tested = testedRange(condition, ctx)
  const reads = discards ? Reads.None : readsOf(pattern.name, arm.thenBranch)
  const proven = condition.kind === 'SliceExpr' && !discards && reads !== Reads.All && alwaysPresent(condition, ctx)
  if (tested || proven) {
    const range = tested ?? rangeParts(condition as AST.SliceExpr, ctx)
    const test = { setup: range.setup.join('\n'), test: tested && tested.fits }
    if (discards) return { ...test, body: branch() }
    const value = `${reads === Reads.All ? range.present : range.at} ${range.count}`
    // Loops over it read the range's parts where they are, unless something
    // in the branch sets one: it is then written again, with them held, and
    // so is what is in it.
    if (reads === Reads.Loops && walksBounds(range) && !ctx.holds) {
      const bound = setToRange(bindingNames, range, value, reads, ctx, { held: false })
      const body = branch()
      if (![range.ptr, range.start, range.end].some((wat) => setsLocalOf(body, wat))) {
        return bindingNames.some((n) => body.includes(`$${n}`)) ? { ...test, body: `${bound}\n${body}` } : { ...test, body, range: tested ? range : undefined }
      }
    }
    const holds = ctx.holds
    ctx.holds = true
    try {
      const bound = setToRange(bindingNames, range, value, reads, ctx)
      return { ...test, body: `${bound}\n${branch()}` }
    } finally {
      ctx.holds = holds
    }
  }
  const thenBody = branch()
  function makeBind(loadVal: string): string {
    if (discards) return ''
    if (bindingNames.length === 1) {
      return `(local.set $${bindingNames[0]} ${loadVal})`
    }
    const sets = [...bindingNames].reverse().map(n => `(local.set $${n})`).join('\n')
    return `${loadVal}\n${sets}`
  }

  const condType = lookupExprType(arm.condition, ctx)
  if (alwaysPresent(arm.condition, ctx)) {
    return { setup: '', test: null, body: `${discards ? discardedElement(arm.condition, ctx, true) ?? dropped(exprToWat(arm.condition, ctx), condType) : makeBind(exprToWat(arm.condition, ctx))}\n${thenBody}` }
  }


  // Index expression: bounds check
  const indexExpr = ungroup(arm.condition)
  if (indexExpr.kind === 'IndexExpr' && !holdsOptionals(indexExpr, ctx)) {
    const { setup, fits, element } = checkedElement(indexExpr, elemType, 'iflet', scratchId(arm.span.start), ctx)
    return { setup: setup.join('\n'), test: fits, body: `${makeBind(element)}\n${thenBody}` }
  }

  const element = testedAddress(arm.condition, ctx)
  if (element) return { setup: element.setup, test: element.fits, body: `${makeBind(element.address)}\n${thenBody}` }

  // An optional: its value held, then tested (presentToWat)
  const uid = scratchId(arm.span.start)
  const ptrLocal = `__iflet_ptr_${uid}`
  const lenLocal = `__iflet_len_${uid}`
  const condWat = exprToWat(arm.condition, ctx)
  const optional = unwrap(condType ?? elemType)

  if (optional.kind === 'slice') {
    // (ptr, len): none where its address is 0
    const bindWat = discards ? '' : bindingNames.map((n, i) =>
      `(local.set $${n} (local.get $${i === 0 ? ptrLocal : lenLocal}))`
    ).join('\n')
    return { setup: `${condWat}\n(local.set $${lenLocal})\n(local.set $${ptrLocal})`, test: `(local.get $${ptrLocal})`, body: `${bindWat}\n${thenBody}` }
  }

  // A ?*T: one i32, none where it is 0
  const bindWat = discards ? '' : `(local.set $${bindingNames[0]} (local.get $${ptrLocal}))`
  return { setup: `(local.set $${ptrLocal} ${condWat})`, test: `(local.get $${ptrLocal})`, body: `${bindWat}\n${thenBody}` }
}

function ifArm(arm: AST.IfExpr | AST.ElifBranch, ctx: CodegenContext, hasResult: boolean): Arm {
  if (arm.pattern) {
    const { setup, test, body, range } = ifLetArm(arm, ctx, hasResult)
    return { setup: marked(setup, arm.condition), test: test && marked(test, arm.condition), body, range }
  }
  const test = marked(exprToWat(arm.condition, ctx), arm.condition)
  return { setup: '', test, body: bodyToWat(arm.thenBranch, ctx, hasResult) }
}

// An if, with its elif branches and its else: the branches tried in turn,
// as testChain writes them, so a long chain of elifs nests no deeper than a
// long chain of ifs written one in the else of another does (#277). The else is written before the elifs, last first.
function ifExprToWat(expr: AST.IfExpr, ctx: CodegenContext): string {
  const type = lookupExprType(expr, ctx)
  const resultTypes = type ? typeToWasm(type) : []
  const resultStr = resultTypes.length > 0 ? `(result ${resultTypes.join(' ')})` : ''
  const hasResult = resultTypes.length > 0
  const exit = ctx.exitingCondition.get(expr)
  const first = exit === 0 ? null : ifArm(expr, ctx, hasResult)
  let otherwise: string
  if (exit !== undefined) {
    // Evaluate the condition itself. An if-let may otherwise defer
    // evaluation to the binding in a body that can never run.
    const arm = exit === 0 ? expr : expr.elifs[exit - 1]
    otherwise = `${discardedExprToWat(arm.condition, ctx)}\n(unreachable)`
  } else {
    // A chain taking every variant apart traps on any other tag.
    otherwise = expr.else_ ? bodyToWat(expr.else_, ctx, hasResult) : hasResult || ctx.exhaustive.has(expr) ? '(unreachable)' : ''
  }
  if (!first) return otherwise
  const elifs: Arm[] = []
  let count = exit === undefined ? expr.elifs.length : exit - 1
  // A chain that takes both variants of an enum of two apart: its tag is a
  // bool, so where the branches before the last have not run, the last
  // one's has, and it is the else, with no test and no trap.
  const last = count > 0 ? expr.elifs[count - 1] : null
  if (exit === undefined && !expr.else_ && ctx.exhaustive.has(expr) && last?.pattern
    && (last.pattern.kind === 'variant' || last.pattern.kind === 'constructor')
    && enumOf(lookupExprType(last.condition, ctx)).variants.length === 2) {
    const arm = ifArm(last, ctx, hasResult)
    otherwise = arm.setup ? `${arm.setup}\n${arm.body}` : arm.body
    count -= 1
  }
  for (let i = count - 1; i >= 0; i--) elifs.unshift(ifArm(expr.elifs[i], ctx, hasResult))
  const arms = [first, ...elifs]
  // A branch that is one loop over the range it is for is that loop, with the
  // range tested once: there is no pass where it is none or empty.
  if (first.range && arms.length === 1 && !otherwise) {
    const loop = `(if $break ${isWalked(first.range)} (then`
    const body = first.body.trim()
    if (body.startsWith(loop) && isSingleExpr(body)) return `${first.setup}\n(if $break ${fitsWalked(first.range)} (then${body.slice(loop.length)}`
  }
  // A branch always taken is the else of those before it
  const always = arms.findIndex((arm) => arm.test === null)
  if (always >= 0) {
    const { setup, body } = arms.splice(always)[0]
    otherwise = setup ? `${setup}\n${body}` : body
  }
  return testChain(
    arms.map((arm): ChainTest => [arm.test as string, arm.body, arm.setup]),
    otherwise,
    resultStr,
    (test, then, rest, setup) => `${setup ? `${setup}\n` : ''}(if ${resultStr} ${test} (then ${then})${rest ? ` (else ${rest})` : ''})`,
    ctx,
  )
}

// A tuple's values, field after field. Its elements are computed in the order
// they are written; where they give the fields in another order (by name, see
// TypeCheckResult.fieldOrder), each value still goes to its field.
function tupleToWat(expr: AST.TupleExpr, ctx: CodegenContext): string {
  // Flatten tuple elements
  const parts = expr.elements.map((elem) => {
    // Shorthand `name:` stands for the variable of that name.
    const value = argValue(elem)
    return value ? exprToWat(value, ctx) : ''
  })
  const order = ctx.fieldOrder.get(expr)
  if (order) return inFieldOrder(expr, parts, order, ctx)
  return parts.filter(Boolean).join(' ')
}

// The values of a tuple's elements, `parts` as written, put in the order of
// the fields: `order` gives the element of each field. An element that is free
// to move is computed at its field's place: nothing that runs before or after
// it can tell (a constant, a local that no other element sets, arithmetic of
// those that cannot trap). The others are computed in the order written: an
// element that comes after its field's place waits there in scratch locals,
// set before an element written after it runs. An order that needs no wait is
// the same instructions as the elements written in the fields' order.
function inFieldOrder(expr: AST.TupleExpr, parts: string[], order: number[], ctx: CodegenContext): string {
  // (what has no effects sets no local: one that is set, another element sets)
  const set = new Set(parts.flatMap((wat) => [...wat.matchAll(/\(local\.(?:set|tee) (\$[^\s()]+)/g)].map(([, name]) => name)))
  const free = parts.map((wat) =>
    isDroppable(wat) && !readsGlobal(wat) && ![...wat.matchAll(/\(local\.get (\$[^\s()]+)/g)].some(([, name]) => set.has(name)))
  const waiting = new Map<number, string[]>()
  const computed = new Set<number>()
  const out: string[] = []
  // Every element before this one is free or computed
  let reached = 0
  for (const element of order) {
    // The elements written before this one that are not free go first, in
    // the order written, each into scratch locals of its own.
    for (; reached < element && !free[element]; reached++) {
      const earlier = reached
      if (free[earlier] || computed.has(earlier)) continue
      const value = argValue(expr.elements[earlier])
      const type = value && valueType(value, ctx)
      if (!type) throw new Error(`Missing type for element ${earlier} of the tuple at offset ${expr.span.start}`)
      const locals = typeToWasm(type).map((wasmType) => scratchLocal(ctx, wasmType))
      out.push(setLocals(locals, parts[earlier]))
      waiting.set(earlier, locals)
      computed.add(earlier)
    }
    const locals = waiting.get(element)
    out.push(locals ? locals.map((local) => `(local.get ${local})`).join(' ') : parts[element])
    computed.add(element)
  }
  return out.filter(Boolean).join(' ')
}

// Sets `locals`, one for each wasm value of `wat`, to its values.
function setLocals(locals: string[], wat: string): string {
  if (locals.length === 1) return `(local.set ${locals[0]} ${wat})`
  const values = trySplitMultiValue(wat, locals.length)
  if (values) return locals.map((local, i) => `(local.set ${local} ${values[i]})`).join(' ')
  return [wat, ...[...locals].reverse().map((local) => `(local.set ${local})`)].join(' ')
}

// Whether `wat` is one parenthesized expression, not several side by side.
function isSingleExpr(wat: string): boolean {
  let depth = 0
  for (let i = 0; i < wat.length; i++) {
    if (wat[i] === '(') depth++
    else if (wat[i] === ')' && --depth === 0) return i === wat.length - 1
  }
  return false
}

// A `to` from one i64 register. Its low bits are already the bits a
// same-width store or a sign extension takes.
function fromI64(expr: AST.Expr, ctx: CodegenContext): AST.Expr | null {
  if (expr.kind !== 'CastExpr' || expr.op !== 'to' || ctx.constants.has(expr) || castPromise(expr, ctx)) return null
  const from = valueType(expr.expr, ctx)
  return from && RT.intBitWidth(from) === 64 ? expr.expr : null
}

// Only the load or conversion being widened can supply the i64 directly.
// The narrow type decides both the width and the sign, even for u32 to i64.
function narrowToI64(expr: AST.Expr, type: ResolvedType, ctx: CodegenContext): string | null {
  const bits = RT.intBitWidth(type)
  if (!bits || bits === 64 || ctx.constants.has(expr)) return null
  const source = ungroup(expr)
  if (source.kind === 'MemberExpr' || source.kind === 'IndexExpr') {
    if (source.kind === 'IndexExpr' && ctx.unproven.has(source)) return null
    const place = memoryPlace(source, ctx)
    if (!place) return null
    return `(i64.load${bits}_${isSigned(type) ? 's' : 'u'}${atOffset(place.offset)} ${place.base()})`
  }
  const operand = fromI64(source, ctx)
  if (!operand) return null
  const from = lookupExprType(operand, ctx)
  if (from?.kind === 'primitive' && type.kind === 'primitive' && RT.holdsRange(type, from)) return exprToWat(operand, ctx)
  if (isSigned(type)) return `(i64.extend${bits}_s ${exprToWat(operand, ctx)})`
  // For u32, wrap + extend_u is two bytes. The mask alone would take six.
  if (bits === 32) return null
  // A value masked already to bits within the width is the number (y & 255)
  const wat = exprToWat(operand, ctx)
  const masked = operandsOf(wat, 'i64.and', 2)
  const mask = masked && /^\(i64\.const (\d+)\)$/.exec(masked[1])?.[1]
  if (mask && BigInt(mask) <= BigInt(2 ** bits - 1)) return wat
  return `(i64.and ${wat} (i64.const ${2 ** bits - 1}))`
}

// An i32 widened to i64. The bit count of an i64 (clz, ctz, popcnt) is computed
// in 64 bits and wrapped to its u8 result: widening it again is the count
// itself, so `x >> ctz(x)` on a u64 stays two instructions.
function extendToI64(wat: string, signed: boolean): string {
  // A constant widened is the wider constant: 8:u32 where a u64 is wanted
  const constant = /^\(i32\.const (-?\d+)\)$/.exec(wat)
  if (constant) {
    const n = BigInt(constant[1])
    return `(i64.const ${signed ? BigInt.asIntN(32, n) : BigInt.asUintN(32, n)})`
  }
  const count = /^\(i32\.wrap_i64 (\(i64\.(?:clz|ctz|popcnt) [\s\S]*\))\s*\)$/.exec(wat)
  if (count && isSingleExpr(count[1])) return count[1]
  // A load is widened as it loads: an unsigned narrow one, which is not
  // negative, either way, a signed one where its sign is extended, and a
  // 32-bit one with the sign asked.
  const load = /^\(i32\.load(8_[su]|16_[su])?((?: offset=\d+)?(?: align=\d+)? [\s\S]*\))$/.exec(wat)
  if (load && isSingleExpr(wat) && (signed || !load[1]?.endsWith('_s'))) return `(i64.load${load[1] ?? `32_${signed ? 's' : 'u'}`}${load[2]}`
  return `(i64.extend_i32_${signed ? 's' : 'u'} ${wat})`
}

// The one operand of `(op X)`, or the two of `(op X Y)`, where `wat` is that.
function operandsOf(wat: string, op: string, n: number): string[] | null {
  if (!wat.startsWith(`(${op} `) || !isSingleExpr(wat)) return null
  return trySplitMultiValue(wat.slice(op.length + 2, -1).trimEnd(), n)
}

// A narrow store takes the low bits of its value: what changes only the bits
// above them (a mask of all of them, a sign extension from them) is left
// out, and the low bits of an i64 are stored from it, with no wrap.
function narrowStore(op: string, value: string): [string, string] {
  const width = op === 'i32.store8' ? 8 : op === 'i32.store16' ? 16 : op === 'i32.store' ? 32 : 0
  if (width === 0) return [op, value]
  const low = (1n << BigInt(width)) - 1n
  let v = value
  for (;;) {
    const masked = operandsOf(v, 'i32.and', 2)
    const mask = masked && /^\(i32\.const (-?\d+)\)$/.exec(masked[1])?.[1]
    if (masked && mask !== undefined && mask !== null && (BigInt(mask) & low) === low) { v = masked[0]; continue }
    const extended = (width <= 8 && operandsOf(v, 'i32.extend8_s', 1)) || (width <= 16 && operandsOf(v, 'i32.extend16_s', 1))
    if (extended) { v = extended[0]; continue }
    break
  }
  const wrapped = operandsOf(v, 'i32.wrap_i64', 1)
  return wrapped ? [`i64.store${width}`, wrapped[0]] : [op, value]
}

// === Optionals (reference 2.5) ===

// The none of an optional type, as its wasm values: a ?*T is the address
// 0, a ?[]T the address 0 and the length 0.
function noneOf(type: ResolvedType): string {
  return unwrap(type).kind === 'slice' ? '(i32.const 0) (i32.const 0)' : '(i32.const 0)'
}

// The two values of `wat`, each as an expression that can be read more than
// once: locals' reads or constants as they are, else through scratch locals,
// which the setup sets.
function heldPair(wat: string, ctx: CodegenContext): { setup: string; first: string; second: string } {
  const parts = trySplitMultiValue(wat, 2)
  if (parts && parts.every(isSimple)) return { setup: '', first: parts[0], second: parts[1] }
  const [a, b] = [scratchLocal(ctx, 'i32'), scratchLocal(ctx, 'i32')]
  return { setup: `${wat} (local.set ${b}) (local.set ${a})`, first: `(local.get ${a})`, second: `(local.get ${b})` }
}

// The address of an optional of `type`, 0 for none: a ?[]T's length is
// dropped, or not read where it is a plain read.
function optionalAddress(type: ResolvedType, wat: string): string {
  if (unwrap(type).kind !== 'slice') return wat
  const parts = trySplitMultiValue(wat, 2)
  return parts && isSimple(parts[1]) ? parts[0] : `(block (result i32) ${wat} (drop))`
}

// 1 where an optional of `type` holds a value, else 0
function presentToWat(type: ResolvedType, wat: string): string {
  return `(i32.ne ${optionalAddress(type, wat)} (i32.const 0))`
}

// Whether two slices are equal: both words are. Two ?[]Ts are equal where
// both are none, whatever their lengths hold (a host may give a none with a
// length), or both are the same slice.
function pairEqualToWat(left: string, right: string, ctx: CodegenContext, optional = false): string {
  // The left one is read before the right one runs, which may write it
  const l = trySplitMultiValue(right, 2)?.every((part) => CONSTANT.test(part)) ? heldPair(left, ctx) : heldPair(`(block (result i32 i32) ${left})`, ctx)
  const r = heldPair(right, ctx)
  const test = optional
    ? `(i32.and (i32.eq ${l.first} ${r.first}) (i32.or (i32.eqz ${l.first}) (i32.eq ${l.second} ${r.second})))`
    : `(i32.and (i32.eq ${l.first} ${r.first}) (i32.eq ${l.second} ${r.second}))`
  const setup = [l.setup, r.setup].filter((x) => x !== '').join(' ')
  return setup ? `(block (result i32) ${setup} ${test})` : test
}

function emitConversion(inner: string, fromType: ResolvedType, toType: ResolvedType, ctx?: CodegenContext): string {
  // A pointer to an array into a slice: the length the array has. A ?*T
  // into a ?[]T keeps its address, so none stays none (its address 0).
  if (unwrap(toType).kind === 'slice') {
    const len = RT.arrayLength(fromType)
    return len === null ? inner : `${inner} (i32.const ${len})`
  }
  // A bool is 0 or 1: it is that number in every integer of 32 bits or
  // fewer as it stands, and a constant one is the constant of a float (#896)
  if (RT.isBool(fromType)) {
    const constant = /^\(i32\.const ([01])\)$/.exec(inner)
    if (constant && isFloat(toType)) return `(${typeToWasmSingle(toType)}.const ${constant[1]})`
    if (RT.isInteger(toType) && typeToWasm(toType).length === 1 && typeToWasmSingle(toType) === 'i32') return inner
  }
  // An 8- or 16-bit result is normalized, as every value exprToWat gives is.
  const narrow = narrowConversion({ wat: inner, clean: true }, fromType, toType)
  if (narrow) return settle(narrow, toType)
  const fromWasm = typeToWasmSingle(fromType)
  const toWasm = typeToWasmSingle(toType)

  // Wide integers (128 bits and up) are several i64 values, least significant
  // first. Their first wasm type is i64, so handle them before the same-type
  // shortcut below.
  const fromWide = wideIntParts(fromType)
  const toWide = wideIntParts(toType)
  if ((fromWide > 0 || toWide > 0) && !isFloat(fromType) && !isFloat(toType)) {
    const fromParts = Math.max(fromWide, 1)
    const toParts = Math.max(toWide, 1)
    let wat = fromWasm === 'i32' ? extendToI64(inner, isSigned(fromType)) : inner
    if (toParts < fromParts) {
      // Narrowing keeps the low parts: drop the high ones off the top of the stack.
      wat += ' ' + Array(fromParts - toParts).fill('(drop)').join(' ')
    } else if (toParts > fromParts) {
      // Unsigned: zero high parts. Signed: copies of the sign, which a helper
      // computes so the source is evaluated once.
      wat = isSigned(fromType)
        ? wideCall(fromParts, `sext_${toParts}`, wat)
        : `${wat} ${Array(toParts - fromParts).fill('(i64.const 0)').join(' ')}`
    }
    if (toWasm === 'i32' && toParts === 1) wat = `${wat} (i32.wrap_i64)`
    return wat
  }

  if (fromWasm === toWasm) return inner

  const fromIsFloat = isFloat(fromType)
  const toIsFloat = isFloat(toType)
  const fromSigned = isSigned(fromType)
  const toSigned = isSigned(toType)

  if (fromIsFloat && !toIsFloat) {
    return `(${toWasm}.trunc_${fromWasm}_${toSigned ? 's' : 'u'} ${inner})`
  }
  if (!fromIsFloat && toIsFloat) {
    return `(${toWasm}.convert_${fromWasm}_${fromSigned ? 's' : 'u'} ${inner})`
  }
  if (fromIsFloat && toIsFloat) {
    if (fromWasm === 'f32' && toWasm === 'f64') {
      return `(f64.promote_f32 ${inner})`
    }
    if (fromWasm === 'f64' && toWasm === 'f32') {
      return `(f32.demote_f64 ${inner})`
    }
  }
  if (fromWasm === 'i32' && toWasm === 'i64') {
    return extendToI64(inner, fromSigned)
  }
  if (fromWasm === 'i64' && toWasm === 'i32') {
    return `(i32.wrap_i64 ${inner})`
  }

  return inner
}

// What a cast says of its value that nothing in the module checks, where this
// build does: that it is below the limit of a ranged type, or, of a number
// made a plain pointer, that it is not 0 (reference 2.10)
function castPromise(expr: AST.CastExpr, ctx: CodegenContext): FailureSite['cast'] | null {
  const type = trustChecked ? lookupExprType(expr, ctx) : undefined
  if (!type) return null
  const to = unwrap(type)
  if (to.kind === 'primitive' && to.max !== undefined) return { type: RT.typeToString(type), limit: to.max }
  const from = lookupExprType(expr.expr, ctx)
  return to.kind === 'pointer' && !to.optional && from && unwrap(from).kind === 'primitive' ? { type: RT.typeToString(type) } : null
}

// A cast, whose value once converted goes through a function that checks its
// promise and gives it back, where that is checked
function castToWat(expr: AST.CastExpr, ctx: CodegenContext): string {
  const value = conversionToWat(expr, ctx)
  const cast = castPromise(expr, ctx)
  if (!cast) return value
  const site = `(i32.const ${-failureSites.push({ path: modulePath, offset: expr.opSpan.start % INSTANCE_STRIDE, cast })})`
  const checked = (name: string, args: string) => {
    castChecks.add(name)
    return `(call ${name} ${args} ${site})`
  }
  if (cast.limit === undefined) return checked('$__cast_not_0', value)
  // One i32, or the i64 parts of a wider number, least significant first
  const slots = typeToWasm(lookupExprType(expr, ctx) as ResolvedType)
  const limits = slots.map((slot, i) => `(${slot}.const ${slot === 'i64' ? BigInt.asUintN(64, cast.limit! >> BigInt(i * 64)) : cast.limit})`)
  return checked(`$__cast_below_${slots.join('_')}`, `${value} ${limits.join(' ')}`)
}

// The functions of those checks: each fails at its site, or gives the value back
function castCheckFuncs(): string[] {
  const check = (name: string, slots: string[], limits: string[], fails: string) => `(func ${name} (param ${slots.join(' ')}${limits.map((slot) => ` ${slot}`).join('')} i32) (result ${slots.join(' ')})
  (if ${fails} (then (call $__assert_fail (local.get ${slots.length + limits.length})) (unreachable)))
  ${slots.map((_, i) => `(local.get ${i})`).join(' ')})`
  return [...castChecks].sort().map((name) => {
    if (name === '$__cast_not_0') return check(name, ['i32'], [], '(i32.eqz (local.get 0))')
    const slots = name.slice('$__cast_below_'.length).split('_')
    // Below: a part is, and those above it are equal
    const below = slots.reduce((rest, slot, i) => {
      const [x, limit] = [`(local.get ${i})`, `(local.get ${slots.length + i})`]
      const less = `(${slot}.lt_u ${x} ${limit})`
      return rest ? `(i32.or ${less} (i32.and (${slot}.eq ${x} ${limit}) ${rest}))` : less
    }, '')
    return check(name, slots, slots, `(i32.eqz ${below})`)
  })
}

function conversionToWat(expr: AST.CastExpr, ctx: CodegenContext): string {
  const type = lookupExprType(expr, ctx)
  const fromType = lookupExprType(expr.expr, ctx)
  // A bool is 0 or 1, in an i8 too: nothing is left to extend (#896)
  const flag = !!type && !!fromType && RT.isBool(fromType) && RT.isInteger(type) && !ctx.coercions.has(expr.expr)
  const narrow = type && !flag && narrowCast(expr, type, ctx)
  if (narrow) return settle(narrow, type)
  if (type && fromType && RT.intBitWidth(type) === 64 && !ctx.coercions.has(expr.expr)) {
    const fused = narrowToI64(expr.expr, fromType, ctx)
    if (fused) return fused
  }
  const inner = exprToWat(expr.expr, ctx)
  if (!fromType || !type) return inner
  if (expr.op === 'asbits') return `(${typeToWasmSingle(type)}.reinterpret_${typeToWasmSingle(fromType)} ${inner})`
  if (expr.op === 'within') return `(${typeToWasmSingle(type)}.trunc_sat_${typeToWasmSingle(fromType)}_${isSigned(type) ? 's' : 'u'} ${inner})`
  return emitConversion(inner, fromType, type, ctx)
}

function arrayToWat(expr: AST.ArrayExpr, ctx: CodegenContext): string {
  const ref = ctx.literalRefs.get(expr.span.start)
  if (ref) {
    const type = lookupExprType(expr, ctx)
    // Emit runtime stores for mixed arrays (elements that aren't compile-time literals)
    const stores = emitRuntimeSlots(expr, ref, ctx)
    if (type?.kind === 'slice') {
      return `${stores}${literalSliceToWat(ref, type)}`
    }
    return `${stores}(i32.const ${ref.ptr})`
  }
  // Value array literal: emit elements directly as stack values
  return expr.elements.map(e => exprToWat(e, ctx)).join(' ')
}

function emitRuntimeSlots(expr: AST.ArrayExpr | AST.RepeatExpr, ref: { ptr: number; len: number }, ctx: CodegenContext): string {
  const type = lookupExprType(expr, ctx)
  if (!type) return ''
  // Get the element type to determine stride
  const elemType = type.kind === 'slice' ? type.element
    : type.kind === 'pointer' && unwrap(type.pointee).kind === 'array' ? (unwrap(type.pointee) as RT.ArrayRT).element
    : null
  if (!elemType) return ''
  const parts: string[] = []
  runtimeStores(expr, elemType, ref.ptr, ctx, parts)
  return parts.length > 0 ? parts.join('\n') + '\n' : ''
}

// The names a block's end has put back, and the prefixes claimLocals has
// tried, counted for a test that they grow with the blocks and not with the
// function.
export const blockWork = { restored: 0, probes: 0 }

// The stores of the values of a literal that are only known when the program
// runs, each at its place from `base`. A row written out in place (in a
// [N][M]T) has its own, at their places in the row.
function runtimeStores(expr: AST.ArrayExpr | AST.RepeatExpr, elemType: ResolvedType, base: number, ctx: CodegenContext, parts: string[]): void {
  const elemSize = byteSize(elemType) ?? 0
  if (elemSize === 0) return
  const u = unwrap(elemType)
  const inPlace = (elem: AST.Expr): AST.ArrayExpr | AST.RepeatExpr | null => {
    let inner = ungroup(elem)
    while (inner.kind === 'AnnotationExpr') inner = ungroup(inner.expr)
    const row = u.kind === 'array' && RT.isValueArray(u)
    return row && (inner.kind === 'ArrayExpr' || inner.kind === 'RepeatExpr') ? inner : null
  }
  // A repeat literal has its value in every slot, computed once per slot as
  // it is for a repeat that is a value. One with nothing to store has no slot
  // to visit, however many it has.
  // (a row in place has something to store where a value in it is known
  // only at run time, at any depth)
  const stored = (e: AST.Expr): boolean => {
    const inner = inPlace(e)
    if (!inner) return isRuntimeExpr(e, ctx)
    // (a repeat of none has nothing to store, whatever it would repeat)
    return inner.kind === 'ArrayExpr' ? inner.elements.some(stored) : (repeatCount(inner, ctx) ?? 0) > 0 && stored(inner.value)
  }
  if (expr.kind === 'RepeatExpr' && !stored(expr.value)) return
  const elements = expr.kind === 'ArrayExpr' ? expr.elements
    : Array<AST.Expr>(repeatCount(expr, ctx) ?? 0).fill(expr.value)
  // Where each element starts: after the elements the ones before it lay
  // out, a string's bytes among them
  const slots = (elem: AST.Expr) => laidOutElements({ kind: 'ArrayExpr', elements: [elem], span: elem.span }, elemType, () => null) as number
  const starts: number[] = []
  let next = 0
  if (expr.kind === 'ArrayExpr') {
    for (const elem of expr.elements) {
      starts.push(next)
      next += slots(elem)
    }
  }
  const each = expr.kind === 'RepeatExpr' ? slots(expr.value) : 0
  // A repeat's value runs once per slot
  if (expr.kind === 'RepeatExpr') repeatedly(ctx, () => elements.forEach(storeSlot))
  else elements.forEach(storeSlot)
  function storeSlot(elem: AST.Expr, i: number): void {
    const at = base + (expr.kind === 'ArrayExpr' ? starts[i] : i * each) * elemSize
    const row = inPlace(elem)
    if (row && u.kind === 'array') {
      runtimeStores(row, u.element, at, ctx, parts)
    } else if (isRuntimeExpr(elem, ctx)) {
      if (u.kind === 'slice') {
        const value = exprToWat(elem, ctx)
        try {
          const valParts = splitMultiValue(value, 2)
          parts.push(`(i32.store (i32.const ${at}) ${valParts[0]})`)
          parts.push(`(i32.store (i32.const ${at + 4}) ${valParts[1]})`)
        } catch {
          parts.push(`(i32.const ${at})\n${value}\n(local.set $__slot_len)\n(i32.store)\n(i32.store (i32.const ${at + 4}) (local.get $__slot_len))`)
        }
      } else {
        parts.push(storeExpression(elemType, { base: () => `(i32.const ${at})`, offset: 0 }, elem, ctx))
      }
    }
  }
}

function isRuntimeExpr(expr: AST.Expr, ctx: CodegenContext): boolean {
  if (expr.kind === 'LiteralExpr') return false
  // A unit variant is its tag, laid out with the literal
  if (expr.kind === 'IdentExpr' && ctx.variants?.has(expr)) return false
  if (expr.kind === 'ArrayExpr') return false
  if (expr.kind === 'RepeatExpr') return false
  if (expr.kind === 'AnnotationExpr') return isRuntimeExpr(expr.expr, ctx)
  // (x) is x
  const inner = ungroup(expr)
  if (inner !== expr) return isRuntimeExpr(inner, ctx)
  // A value the checker worked out (1 + 1, sizeof(u64), a def, the name of
  // data) is laid out with the literal.
  if (ctx.constants.has(expr)) return false
  // A type that is called, Vec(u32)(p, 0, cap), is the struct of its arguments.
  const built = expr.kind === 'CallExpr' ? ctx.calls.get(expr) : undefined
  if (built?.kind === 'TupleExpr') return isRuntimeExpr(built, ctx)
  // A struct written out from literals, as a tuple or a constructor, is data
  // too; one runtime field makes the whole struct runtime. A type's name is
  // the identifier that starts with a capital letter.
  const fields = expr.kind === 'TupleExpr' ? expr.elements
    : expr.kind === 'CallExpr' && expr.callee.kind === 'IdentExpr' && /^[A-Z]/.test(expr.callee.name) ? expr.args
    : null
  if (fields) return fields.some((field) => !field.value || isRuntimeField(field.value, ctx))
  return true
}

// Inside a struct an array literal is a field of its own ([N]T, or a slice
// that points at it): runtime when one of its elements is, or the value it
// repeats.
function isRuntimeField(expr: AST.Expr, ctx: CodegenContext): boolean {
  let e = ungroup(expr)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  if (e.kind === 'ArrayExpr') return e.elements.some((x) => isRuntimeField(x, ctx))
  if (e.kind === 'RepeatExpr') return isRuntimeField(e.value, ctx)
  return isRuntimeExpr(e, ctx)
}

function repeatToWat(expr: AST.RepeatExpr, ctx: CodegenContext): string {
  const ref = ctx.literalRefs.get(expr.span.start)
  if (ref) {
    const type = lookupExprType(expr, ctx)
    // A value only known when the program runs is stored into every slot.
    const stores = emitRuntimeSlots(expr, ref, ctx)
    if (type?.kind === 'slice') {
      return `${stores}${literalSliceToWat(ref, type)}`
    }
    return `${stores}(i32.const ${ref.ptr})`
  }
  // Value repeat literal: emit element N times
  const countVal = repeatCount(expr, ctx)
  if (countVal !== null) {
    const elem = repeatedly(ctx, () => exprToWat(expr.value, ctx))
    return Array(countVal).fill(elem).join(' ')
  }
  return `(i32.const 0)`
}

// A value of an enum as registers that can be read more than once (a
// variable's, a global's, a field of one held by value, as they are; anything
// else, a subject in memory among them, evaluated once into scratch locals,
// last register first), and what sets those
function enumRegisters(value: AST.Expr, e: RT.EnumRT, ctx: CodegenContext): [string, string[]] {
  const wat = exprToWat(value, ctx)
  const wasm = typeToWasm(e)
  const parts = trySplitMultiValue(wat, wasm.length)
  if (parts?.every((p) => /^\((?:local\.get|global\.get) [^\s()]+\)$/.test(p))) return ['', parts]
  const temps = wasm.map((w) => scratchLocal(ctx, w))
  return [[wat, ...[...temps].reverse().map((t) => `(local.set ${t})`)].join('\n'), temps.map((t) => `(local.get ${t})`)]
}

// The test that a value is the variant a pattern names
function variantTest(pattern: AST.LetPattern, tag: string, e: RT.EnumRT, ctx: CodegenContext): string {
  const k = ctx.patternVariants?.get(pattern)
  if (k === undefined) throw new Error('a variant pattern the checker did not resolve')
  return tagIs(tag, k, e.variants.length)
}

// The test that a tag is variant k's. The tag of an enum of two variants is
// tested as a bool: any tag but 0 is the second variant's (a host's tag is
// trusted, and --check-host refuses one no variant has where it comes in).
function tagIs(tag: string, k: number, variants: number): string {
  if (variants === 2) return k === 0 ? `(i32.eqz ${tag})` : tag
  return `(i32.eq ${tag} (i32.const ${k}))`
}

// The test that a tag is one of these variants' (by index, in order), or null
// where it always is. `known`: the tag is one the enum has. Where it may be
// another (a host's), that one is no variant's, but for an enum of two, whose
// tag is tested as a bool.
function tagIn(tag: string, ks: number[], variants: number, known: boolean): string | null {
  if (ks.length === variants && (known || variants === 2)) return null
  if (ks.length === 1) return tagIs(tag, ks[0], variants)
  if (known && ks.length === variants - 1) {
    const other = ks.findIndex((k, i) => k !== i)
    if (other === 0) return tag
    if (other > 0) return `(i32.ne ${tag} (i32.const ${other}))`
  }
  const tests: string[] = []
  for (let i = 0; i < ks.length; ) {
    let n = 1
    while (ks[i + n] === ks[i] + n) n++
    const from = ks[i] === 0 ? tag : `(i32.sub ${tag} (i32.const ${ks[i]}))`
    tests.push(n === 1 ? tagIs(tag, ks[i], variants) : `(i32.lt_u ${from} (i32.const ${n}))`)
    i += n
  }
  return tests.reduce((a, b) => `(i32.or ${a} ${b})`)
}

// What is done for each variant of an enum (each[k], for the one that tag k
// names), where the order of it does not matter, as traps alone have none:
// what several variants do alike is written once, under one test of the tag,
// unless that takes more bytes than apart. So an enum in several payloads, at
// the same registers, is checked once, however deep they nest.
function byVariant(each: string[][], tag: string, known: boolean): string[] {
  const under = (parts: string[][]): string[] => {
    const variantsOf = new Map<string, number[]>()
    parts.forEach((of, k) => {
      for (const part of new Set(of)) variantsOf.set(part, [...(variantsOf.get(part) ?? []), k])
    })
    const groups = new Map<string, { ks: number[]; parts: string[] }>()
    for (const [part, ks] of variantsOf) {
      const group = groups.get(ks.join())
      if (group) group.parts.push(part)
      else groups.set(ks.join(), { ks, parts: [part] })
    }
    return [...groups.values()].flatMap(({ ks, parts }) => {
      const test = tagIn(tag, ks, each.length, known)
      return test === null ? parts : [`(if ${test} (then ${parts.join(' ')}))`]
    })
  }
  const shared = under(each)
  const whole = under(each.map((of) => (of.length ? [of.join(' ')] : [])))
  return aboutBytes(shared) <= aboutBytes(whole) ? shared : whole
}

// About how many bytes folded instructions take in a module: one for each, two
// more for the type and the end of an `if`, and their constants and locals
function aboutBytes(wat: string[]): number {
  let bytes = 0
  for (const [, op, constant] of wat.join(' ').matchAll(/\(([a-z0-9._]+)(?: (-?\w+)\))?/g)) {
    if (op === 'then' || op === 'else') continue
    bytes += op === 'if' ? 3 : op.includes('.const') ? 2 + Math.floor(BigInt(constant).toString(2).length / 7) : /^(local|memory)/.test(op) ? 2 : 1
  }
  return bytes
}

// The sets of the names a variant pattern binds, each from its slots
function patternBindingsToWat(pattern: AST.LetPattern, e: RT.EnumRT, regs: string[], ctx: CodegenContext): string[] {
  if (pattern.kind !== 'constructor') return []
  const k = ctx.patternVariants?.get(pattern)
  if (k === undefined) return []
  const fields = e.variants[k].fields ?? []
  const slots = RT.enumSlots(e)
  // Where each field's values start among the slots
  const starts: number[] = []
  let at = 0
  for (const f of fields) {
    starts.push(at)
    at += typeToWasm(f.type).length
  }
  const sets: string[] = []
  const bind = (j: number, offset: number) => {
    const names = ctx.patternLocals?.get(offset)
    if (!names) throw new Error(`Missing locals for the binding at offset ${offset}`)
    const from = typeToWasm(fields[j].type)
    names.forEach((name, i) => {
      const slot = starts[j] + i
      sets.push(`(local.set $${name} ${toSlot(regs[1 + slot], from[i], slots[slot], 'out')})`)
    })
  }
  pattern.elements.forEach((part, position) => {
    if (part.kind === 'positional') {
      if (part.pattern.kind === 'binding') bind(position, part.pattern.span.start)
      return
    }
    const j = RT.fieldIndex(fields, part.field)
    if (part.kind === 'namedShort') bind(j, part.span.start)
    else if (part.pattern.kind === 'binding') bind(j, part.pattern.span.start)
  })
  return sets
}

// Runs `emit` with the names a pattern binds standing for their locals
function withPatternBindings<T>(pattern: AST.LetPattern, ctx: CodegenContext, emit: () => T): T {
  const bound: [string, string[]][] = []
  const visit = (p: AST.LetPattern) => {
    if (p.kind !== 'constructor') return
    for (const part of p.elements) {
      const binding = partBinding(part)
      const names = binding && ctx.patternLocals?.get(binding.at)
      if (binding && names) bound.push([binding.name, names])
    }
  }
  visit(pattern)
  const run = (i: number): T => (i >= bound.length ? emit() : withBinding(ctx, bound[i][0], bound[i][1], () => run(i + 1)))
  return run(0)
}

function sizeofToWat(expr: AST.SizeofExpr, ctx: CodegenContext): string {
  // Get the resolved type from the checker
  const type = lookupExprType(expr, ctx)
  if (type && type.kind === 'comptime_int') {
    // The checker already computed the size and stored it as comptime_int
    return `(i32.const ${type.values[0]})`
  }
  // The operand as the checker resolved it: only the checker knows what a type
  // parameter was bound to.
  const operand = ctx.types.get(typeKey(expr.span.start, 'SizeofType'))
  if (!operand) throw new Error(`Missing type for sizeof operand at offset ${expr.span.start}`)
  return `(i32.const ${byteSize(operand) ?? 0})`
}

// === Statement Codegen ===

export function stmtToWat(stmt: AST.Statement, ctx: CodegenContext): string {
  switch (stmt.kind) {
    // A nested function is a function of the module, emitted after the one
    // that declares it (N20).
    case 'FuncDecl':
    case 'TypeFuncDecl':
      return ''
    case 'LetStmt':
      return letToWat(stmt, ctx)
    case 'PatternAssign':
      return patternAssignToWat(stmt, ctx)
    case 'AssignmentStmt':
      return assignToWat(stmt, ctx)
    case 'ReturnStmt':
      return returnToWat(stmt, ctx)
    case 'ExpressionStmt':
      return ctx.traps.has(stmt) ? '(unreachable)' : discardedExprToWat(stmt.expr, ctx)
    case 'DeferStmt':
      // Emitted where control leaves the block; see deferredToWat.
      ctx.deferFrames?.at(-1)?.defers.push(stmt.expr)
      return ''
    case 'WhileStmt':
    case 'LoopStmt':
    case 'ForStmt':
    case 'DoStmt': {
      // A do is wasm's block; break leaves it. Unnamed, its label is $do,
      // as an unnamed loop's are $break and $continue: an unnamed break goes
      // to the innermost of them, which hides any of the same name outside.
      const label = stmt.kind === 'LoopStmt' || stmt.kind === 'DoStmt' ? stmt.label : null
      const kind = stmt.kind === 'DoStmt' ? 'do' : 'loop'
      const named = label ? `$${label.name}` : null
      const target: BranchTarget = {
        kind,
        name: label?.name ?? null,
        breakTo: named ? (kind === 'do' ? named : `${named}.break`) : kind === 'do' ? '$do' : '$break',
        continueTo: kind === 'do' ? null : named ?? '$continue',
        depth: ctx.deferFrames?.length ?? 0,
      }
      ctx.targets ??= []
      ctx.targets.push(target)
      try {
        let code: string
        if (stmt.kind === 'WhileStmt') code = whileToWat(stmt, ctx)
        else if (stmt.kind === 'LoopStmt') code = loopToWat(stmt, target, ctx)
        else if (stmt.kind === 'DoStmt') code = `(block ${target.breakTo}\n  ${bodyToWat(stmt.body, ctx)}\n)`
        else {
          code = forToWat(stmt, ctx)
          if (target.iterable?.breaks) code = `(block $break ${code})`
        }
        return code
      } finally {
        ctx.targets.pop()
      }
    }
    case 'BreakStmt':
    case 'ContinueStmt':
      return branchToWat(stmt, ctx)
    case 'AssertStmt':
      if (ctx.testMode) {
        // An instance's offsets are its generic's; one of another module is
        // a place of the build's list
        const offset = stmt.span.start % INSTANCE_STRIDE
        const at = ctx.assertPath === undefined ? offset : -failureSites.push({ path: ctx.assertPath, offset })
        return `(if (i32.eqz ${exprToWat(stmt.expr, ctx)}) (then (call $__assert_fail (i32.const ${at})) (unreachable)))`
      }
      return `(if (i32.eqz ${exprToWat(stmt.expr, ctx)}) (then (unreachable)))`
    default:
      throw new Error(`Unhandled statement kind: ${(stmt as AST.Statement).kind}`)
  }
}

// An expression evaluated for its effect, dropping any result.
function discardedExprToWat(expr: AST.Expr, ctx: CodegenContext): string {
  // A call that assigns captured variables back, as a statement: no block
  const nested = nestedCallOf(expr, ctx)
  if (nested && nested.info.writes.length > 0) {
    const wat = nestedCallToWat(nested.call, nested.info, ctx, true)
    const slots = nested.info.returns.flatMap((t) => typeToWasm(t)).length
    return slots > 0 ? `${wat}\n${Array(slots).fill('(drop)').join('\n')}` : wat
  }
  const element = discardedElement(expr, ctx)
  if (element !== null) return element
  const exprWat = exprToWat(expr, ctx)
  const exprType = lookupExprType(expr, ctx)
  return exprType && exprType.kind !== 'void' ? dropped(exprWat, exprType) : exprWat
}

// The deferred expressions of the innermost `count` open blocks, newest first.
function deferredToWat(ctx: CodegenContext, count: number): string {
  const frames = ctx.deferFrames ?? []
  const out: string[] = []
  for (let f = frames.length - 1; f >= Math.max(0, frames.length - count); f--) {
    for (let d = frames[f].defers.length - 1; d >= 0; d--) out.push(marked(discardedExprToWat(frames[f].defers[d], ctx), frames[f].defers[d]))
  }
  return out.join('\n')
}

// The loop or do a break or continue goes to (as the checker's checkBranch
// finds it). It unwinds only blocks opened inside that loop or do.
function branchTarget(stmt: AST.BreakStmt | AST.ContinueStmt, ctx: CodegenContext): { label: string; frames: number } {
  const name = stmt.label?.name
  const breaks = stmt.kind === 'BreakStmt'
  const targets = ctx.targets ?? []
  let at = targets.length - 1
  while (at >= 0 && !(name ? targets[at].name === name : breaks || targets[at].kind === 'loop')) at--
  const target = targets[at]
  const label = target && (breaks ? target.breakTo : target.continueTo)
  if (!target || !label) throw new Error('branch outside a loop')
  if (target.iterable) target.iterable[breaks ? 'breaks' : 'continues'] = true
  if (breaks) target.broken = true
  return { label, frames: (ctx.deferFrames?.length ?? 0) - target.depth }
}

// The local.set / drop sequence that unpacks a tuple value on the stack into a
// tuple pattern's variables. Elements match fields by name (x:, x: y) or by
// position (a, b); a field no element names is dropped. Values come off the
// stack last field first, and a field that flattens to several wasm values
// fills (or drops) that many. An element that is a tuple pattern itself takes
// its field the same way. `registers` says where a variable is held: a `let`
// declares locals, and a `set` writes the locals or globals that are there.
function tuplePatternSets(
  pattern: AST.TuplePattern,
  tupleType: RT.TupleRT,
  ctx: CodegenContext,
  // `at`: where the name is written, which the checker found it from
  registers: (name: string, at: number) => Registers | null = (name) => ({ names: ctx.locals.get(name) ?? [name], global: false }),
  // The value's own type, where a variable's is wider than its field's: the
  // field is converted on the stack, as it is set
  from = tupleType,
): string {
  const partFor = new Map<number, AST.Pattern>()
  pattern.elements.forEach((elem, position) => {
    if (elem.kind === 'named') {
      const index = RT.fieldIndex(tupleType.fields, elem.field)
      if (index >= 0) partFor.set(index, { kind: 'IdentPattern', name: elem.binding ?? elem.field, span: { ...elem.span, start: namedPartAt(elem) } })
    } else {
      partFor.set(position, elem.pattern)
    }
  })
  const sets: string[] = []
  for (let i = tupleType.fields.length - 1; i >= 0; i--) {
    const fieldType = tupleType.fields[i].type
    const part = partFor.get(i)
    const inner = unwrap(fieldType)
    const own = from.fields[i].type
    const held = unwrap(own)
    if (part?.kind === 'TuplePattern' && inner.kind === 'tuple') {
      sets.push(tuplePatternSets(part, inner, ctx, registers, held.kind === 'tuple' ? held : inner))
      continue
    }
    // _ binds nothing: its field is dropped, as a field no part takes is
    const regs = part?.kind === 'IdentPattern' && part.name !== '_' ? registers(part.name, part.span.start) : null
    const wasm = typeToWasm(regs ? fieldType : own)
    const slots = wasm.length
    // The field is at the top of the stack when its set is reached, so it is
    // converted there: the instruction's operand is not written
    if (regs && wasm.join() !== typeToWasm(own).join()) sets.push(emitConversion('', own, fieldType, ctx).trim().replaceAll(' )', ')'))
    for (let k = slots - 1; k >= 0; k--) {
      const name = regs?.names[k]
      sets.push(regs && name ? `(${regs.global ? 'global' : 'local'}.set $${name})` : '(drop)')
    }
  }
  return sets.join('\n')
}

// From a `let` on, the names it declares stand for its variables, and those
// of a `for` in its body, as the checker has them: a `for` of a name in one
// branch and a `let` of it in another are two variables.
function enterDeclared(stmt: AST.LetStmt | AST.ForStmt, ctx: CodegenContext): void {
  const block = ctx.blockNames?.at(-1)
  for (const [name, names] of ctx.declared?.get(stmt) ?? []) {
    if (block && !block.has(name)) block.set(name, ctx.locals.get(name))
    ctx.locals.set(name, names)
  }
}

// A value computed for _, or as a statement, and dropped: each wasm value it
// is, where the code says which, for its effects alone
function dropped(value: string, type: ResolvedType | undefined): string {
  const count = type ? typeToWasm(type).length : 1
  if (count === 0) return value
  const parts = trySplitMultiValue(value, count)
  return parts ? parts.map(effectsOf).filter(Boolean).join('\n') : [value, ...Array(count).fill('(drop)')].join('\n')
}

// What one value does where nothing takes it. An operator that cannot trap is
// left out, for its operands' effects, in their order.
function effectsOf(value: string): string {
  if (isDroppable(value)) return ''
  const operator = /^\((?:select|[if](?:32|64)\.(?!store)\w+) (?=\()/.exec(value)
  if (operator && isSingleExpr(value) && TRAPS.exec(value)?.index !== 0) {
    const rest = value.slice(operator[0].length, -1).trimEnd()
    const operands = trySplitMultiValue(rest, 3) ?? trySplitMultiValue(rest, 2) ?? (isSingleExpr(rest) && oneValue(rest) ? [rest] : null)
    if (operands) return operands.map(effectsOf).filter(Boolean).join('\n')
  }
  return `${value}\n(drop)`
}

// An expression evaluated for _: an element that a proven index is at is not
// loaded where `unloaded`, or where it is data's own, which a load of cannot
// trap. Its address is computed, for its effects.
function discardedElement(expr: AST.Expr, ctx: CodegenContext, unloaded = false): string | null {
  const element = withoutFallback(expr, ctx)
  // Of a proven range, what its slice and its bounds do: no more is read
  if (element.kind === 'SliceExpr' && alwaysPresent(element, ctx)) {
    return [element.object, element.start, element.end].map((e) => (e ? discardedExprToWat(e, ctx) : '')).filter(Boolean).join('\n')
  }
  if (element.kind !== 'IndexExpr' || !ctx.proven.has(element)) return null
  const place = unloaded || isData(ungroup(element.object), ctx) ? memoryPlace(element, ctx) : null
  return place && effectsOf(place.base())
}

// What the receiver of a length in its type does (b.items.len): a place is not
// read, as only its type is asked for. Its address is computed, for its
// effects, and any other value is computed and dropped.
function unread(expr: AST.Expr, type: ResolvedType, ctx: CodegenContext): string {
  let receiver = ungroup(expr)
  while (receiver.kind === 'AnnotationExpr') receiver = ungroup(receiver.expr)
  if (registersOf(receiver, ctx)) return ''
  const place = memoryPlace(receiver, ctx)
  return place ? effectsOf(place.base()) : dropped(exprToWat(expr, ctx), type)
}

function isData(expr: AST.Expr, ctx: CodegenContext): boolean {
  if (expr.kind !== 'IdentExpr' || ctx.locals.has(expr.name) || ctx.params.has(expr.name)) return false
  const sym = namedSymbol(expr, ctx)
  return sym?.kind === 'def' && sym.value.kind === 'data_ptr'
}

function letToWat(stmt: AST.LetStmt, ctx: CodegenContext): string {
  if (!stmt.value) {
    enterDeclared(stmt, ctx)
    return ''
  }
  if (stmt.pattern.kind === 'IdentPattern' && stmt.pattern.name === '_') {
    const type = ctx.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
    return discardedElement(stmt.value, ctx) ?? dropped(exprToWat(stmt.value, ctx), type)
  }
  // The value is computed before the variable is there.
  const ranged = ['SliceExpr', 'CoalesceExpr'].includes(ungroup(stmt.value).kind) && lookupExprType(stmt.value, ctx)?.kind === 'slice'
  const reads = ranged && stmt.pattern.kind === 'IdentPattern' && ctx.after ? readsOf(stmt.pattern.name, ctx.after()) : Reads.All
  const elements = reads === Reads.All ? null : elementsOf(stmt.value, ctx)
  const valueWat = elements ? [...elements.setup, elements.pair].join('\n') : exprToWat(stmt.value, ctx)
  enterDeclared(stmt, ctx)

  if (stmt.pattern.kind === 'IdentPattern') {
    const name = stmt.pattern.name
    const value = valueWat

    // Get type from pattern offset (where checker stores it) - must be concretized
    const type = ctx.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
    if (!type) {
      throw new Error(`Missing type for local '${name}' at offset ${stmt.pattern.span.start}`)
    }
    // The locals collectLocals gave the variable.
    const names = ctx.locals.get(name)
    if (!names) throw new Error(`Missing locals for '${name}' at offset ${stmt.pattern.span.start}`)
    if (elements?.range) return [...elements.setup, setToRange(names, elements.range, elements.pair, reads, ctx, { tested: elements.tested })].join('\n')
    return setRegisters({ names, global: false }, value, true)
  }

  if (stmt.pattern.kind === 'TuplePattern') {
    // Get tuple type to know field order
    const tupleType = ctx.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
    if (!tupleType || tupleType.kind !== 'tuple') {
      throw new Error(`Missing tuple type for pattern at offset ${stmt.pattern.span.start}`)
    }

    const own = lookupExprType(stmt.value, ctx)
    const from = own && unwrap(own).kind === 'tuple' ? (unwrap(own) as RT.TupleRT) : undefined
    return `${valueWat}\n${tuplePatternSets(stmt.pattern, tupleType, ctx, undefined, from)}`
  }

  return ''
}

function patternAssignToWat(stmt: AST.PatternAssign, ctx: CodegenContext): string {
  const value = exprToWat(stmt.value, ctx)
  // The pattern names variables that are there already: locals or
  // globals, each found where its name is written (a test's import by its
  // declaration)
  const registers = (name: string, at: number) => registersOf({ kind: 'IdentExpr', name, span: { start: at, end: at + name.length } }, ctx)
  const valueType = lookupExprType(stmt.value, ctx)
  const own = valueType && unwrap(valueType)
  const held = ctx.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
  if (own?.kind !== 'tuple' || held?.kind !== 'tuple') {
    throw new Error(`Missing tuple type for the pattern at offset ${stmt.pattern.span.start}`)
  }
  return `${value}\n${tuplePatternSets(stmt.pattern, held, ctx, registers, own)}`
}

function coerceWasmType(wat: string, fromWt: string, toWt: string, signed: boolean): string {
  if (fromWt === toWt) return wat
  if (fromWt === 'i32' && toWt === 'i64') return extendToI64(wat, signed)
  if (fromWt === 'i64' && toWt === 'i32') {
    // (a constant is the constant of its low 32 bits: a count written 7:u64)
    const constant = /^\(i64\.const (-?\d+)\)$/.exec(wat)
    return constant ? `(i32.const ${BigInt.asIntN(32, BigInt(constant[1]))})` : `(i32.wrap_i64 ${wat})`
  }
  return wat
}

function assignToWat(stmt: AST.AssignmentStmt, ctx: CodegenContext): string {
  if (stmt.target.kind === 'SliceExpr') return rangeAssignToWat(stmt.target, stmt.value, ctx)
  if (stmt.op === '=') return assignLvalue(stmt.target, stmt.value, ctx)
  const isPlace = stmt.target.kind === 'IdentExpr' || stmt.target.kind === 'MemberExpr' || stmt.target.kind === 'IndexExpr'
  const placeType = isPlace ? lookupExprType(stmt.target as AST.Expr, ctx) : undefined
  const op = stmt.op.slice(0, -1)
  // A narrow integer stored to memory (by store8 or store16) keeps its low
  // bits alone, and so does the operand of a compound assignment that needs
  // only their low bits: neither is normalized.
  const stored = !!placeType && !!narrowName(placeType) && !registersOf(stmt.target as AST.Expr, ctx) && !!memoryPlace(stmt.target as AST.Expr, ctx)
  const lowValue = placeType && LOW_BITS_OPS.has(op) && op !== '<<' ? narrowOf(stmt.value, placeType, ctx) : null
  const value = lowValue?.wat ?? (placeType && SHIFT_OPS.has(op) ? countToWat(stmt.value, placeType, false, ctx) : exprToWat(stmt.value, ctx))

  let current = lvalueToWat(stmt.target, ctx)
  let assign = (result: string) => assignLvalue(stmt.target, result, ctx)
  // x op= v reads and writes one place, so its address is evaluated once:
  // one with effects (xs[next()] += 1) goes into a scratch local.
  const place = isPlace ? memoryPlace(stmt.target as AST.Expr, ctx) : null
  const addr = place?.base()
  if (place && addr !== undefined && placeType && !isRepeatable(addr)) {
    const tmp = scratchLocal(ctx, 'i32')
    current = loadFromMemory(placeType, `(local.get ${tmp})`, ctx, place.offset)
    assign = (result) => `(local.set ${tmp} ${addr})\n${storeToMemory(placeType, `(local.get ${tmp})`, result, ctx, undefined, place.offset)}`
  }
  // x op= v is x = x op v in x's type: the checker has widened v to it.
  const type = placeType
  if (!type) {
    throw new Error(`Missing type for assignment at offset ${stmt.target.span.start}`)
  }
  const rhs = SHIFT_OPS.has(op) ? shiftCountToWat(value, valueType(stmt.value, ctx), type) : value
  const nv = wideIntParts(type)
  if (nv > 1) return assign(wideCall(nv, wideBinaryOp(op, type), current, rhs))
  const result = scalarBinary(op, type, current, rhs, lowValue?.clean ?? true)
  return assign(stored ? result.wat : settle(result, type))
}

function lvalueToWat(target: AST.LValue, ctx: CodegenContext): string {
  if (target.kind === 'IdentExpr') {
    return identToWat(target, ctx)
  }
  if (target.kind === 'MemberExpr') {
    return memberToWat(target, ctx)
  }
  if (target.kind === 'IndexExpr') {
    return indexToWat(target, ctx)
  }
  return ''
}

// Assigns a value to a place: the registers of a variable or of a member of
// one, or memory.
function assignLvalue(target: AST.LValue, value: string | AST.Expr, ctx: CodegenContext): string {
  if (target.kind !== 'IdentExpr' && target.kind !== 'MemberExpr' && target.kind !== 'IndexExpr') return ''
  const regs = registersOf(target, ctx)
  const registerValue = () => typeof value === 'string' ? value : exprToWat(value, ctx)
  if (regs) return setRegisters(regs, registerValue())
  const place = memoryPlace(target, ctx)
  if (place) {
    const type = lookupExprType(target, ctx)
    if (!type) {
      throw new Error(`Missing type for store at offset ${target.span.start}`)
    }
    return typeof value === 'string'
      ? storeToMemory(type, place.base(), value, ctx, undefined, place.offset)
      : storeExpression(type, place, value, ctx)
  }
  if (target.kind === 'IdentExpr') return `(local.set $${target.name} ${registerValue()})`
  throw new Error(`Cannot assign to this expression at offset ${target.span.start}`)
}

function returnToWat(stmt: AST.ReturnStmt, ctx: CodegenContext): string {
  // The value is computed first and stays on the stack while every open block's
  // deferred expressions run (they leave the stack as they found it).
  const deferred = deferredToWat(ctx, ctx.deferFrames?.length ?? 0)
  // The variables a nested function writes go back last, read after its
  // deferred expressions have run (N25, N27).
  const writesBack = ctx.writesBack ? `${ctx.writesBack} ` : ''
  const run = `${deferred ? `${deferred} ` : ''}${writesBack}`
  const cond = stmt.when && exprToWat(stmt.when, ctx)
  const value = stmt.value ? `${exprToWat(stmt.value, ctx)} ` : ctx.resultGets ? `${ctx.resultGets} ` : ''
  // In an inline function's body put in at a call, a return ends that
  // body: the last statement by being last, any other by leaving its block
  // (inlineCallToWat).
  const inline = ctx.inlineExit
  if (inline && inline.tail === stmt && !cond) return `${value}${run}`.trim()
  if (!inline && ctx.tailReturn === stmt && !cond) return `${value}${run}`.trim()
  if (inline) inline.used = true
  const exit = `${value}${run}${inline ? `(br ${inline.label})` : '(return)'}`
  return cond ? `(if ${cond} (then ${exit}))` : exit
}

// Emits code that runs more than once where it stands, outside a loop's
// body: a loop's condition, a repeated value.
function repeatedly<T>(ctx: CodegenContext, emit: () => T): T {
  ctx.repeated = (ctx.repeated ?? 0) + 1
  try {
    return emit()
  } finally {
    ctx.repeated--
  }
}

function whileToWat(stmt: AST.WhileStmt, ctx: CodegenContext): string {
  // The condition runs on every pass, as the body does
  const cond = marked(repeatedly(ctx, () => exprToWat(stmt.condition, ctx)), stmt.condition)
  const body = bodyToWat(stmt.body, ctx)

  return `(block $break
    (loop $continue
      (br_if $break (i32.eqz ${cond}))
      ${body}
      (br $continue)
    )
  )`
}

function loopToWat(stmt: AST.LoopStmt, target: BranchTarget, ctx: CodegenContext): string {
  const body = bodyToWat(stmt.body, ctx)

  return `(block ${target.breakTo}
    (loop ${target.continueTo}
      ${body}
      (br ${target.continueTo})
    )
  )`
}

// Whether a loop's count or address, read from one register (a local or a
// global), is still what it was where the loop reads it again: nothing that a
// pass runs, `pass`, changes it.
function steadyRead(wat: string, pass: string): boolean {
  return /^\((?:local|global)\.get \$[^\s()]+\s*\)$/.test(wat) && !changes(pass, wat)
}

// The two scratch locals of an element loop: the pointer (`$p` in 11.3), and
// the end address of a *[N]T walk (`$end`) or the elements a slice walk has
// left (`$left`).
function forLocals(stmt: AST.ForStmt, ctx: CodegenContext): [string, string] {
  const uid = scratchId(stmt.span.start)
  const type = lookupExprType(stmt.iterable, ctx)
  const slice = type !== undefined && unwrap(type).kind === 'slice'
  return [`__for_ptr_${uid}`, slice ? `__for_left_${uid}` : `__for_end_${uid}`]
}

// Whether a for loop walks elements, rather than counting
function elementLoop(stmt: AST.ForStmt, ctx: CodegenContext): boolean {
  const t = lookupExprType(stmt.iterable, ctx)
  return !(t && (t.kind === 'primitive' || t.kind === 'comptime_int'))
}

function forToWat(stmt: AST.ForStmt, ctx: CodegenContext): string {
  // The locals collectLocals gave the loop's variables, which its names stand
  // for in the body only: neither in the iterable nor after the loop.
  const outside = [stmt.binding.value, stmt.binding.index].flatMap((n) => (n ? [[n, ctx.locals.get(n)] as const] : []))
  enterDeclared(stmt, ctx)
  const valueLocals = ctx.locals.get(stmt.binding.value) ?? [stmt.binding.value]
  const valueName = valueLocals[0]
  const indexName = stmt.binding.index ? (ctx.locals.get(stmt.binding.index) ?? [stmt.binding.index])[0] : undefined

  const body = bodyToWat(stmt.body, ctx)
  // Whether a break in the body leaves this loop
  const bodyBreaks = !!ctx.targets?.at(-1)?.broken

  // Check if iterable is a comptime integer (for i in N)
  const iterType = lookupExprType(stmt.iterable, ctx)
  for (const [name, names] of outside) {
    if (names) ctx.locals.set(name, names)
    else ctx.locals.delete(name)
  }
  // A branch in the iterable leaves this for or retries its evaluation.
  // Ordinary iterables need neither extra label. Nested loops record
  // their branches in their own scope.
  const scope = ctx.targets?.at(-1)
  if (!scope || !iterType) throw new Error('for loop without scope or iterable type')
  scope.iterable = { breaks: false, continues: false }
  // A loop reads only the elements there are, and their number
  const named = ungroup(stmt.iterable)
  const known = named.kind === 'IdentExpr' ? ctx.ranges?.get(ctx.locals.get(named.name) ?? []) : undefined
  const elements = known ? { setup: [], pair: exprToWat(stmt.iterable, ctx), ...known } : elementsOf(stmt.iterable, ctx)
  const value = elements.setup.length === 0 ? elements.pair : `(block (result i32 i32)\n${elements.setup.join('\n')}\n${elements.pair})`
  const iterWat = scope.iterable.continues ? `(loop $continue (result ${typeToWasm(iterType).join(' ')}) ${value})` : value

  if (iterType.kind === 'primitive' || iterType.kind === 'comptime_int') {
    // Count loop: i = 0, then, if there is a pass, a loop tested at its
    // bottom (11.3):
    //   (local.set $i (i32.const 0))
    //   (if $break GUARD (then
    //     (loop $__next
    //       (block $continue BODY)
    //       (br_if $__next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) COUNT)))))
    // `continue` leaves the $continue block for the step, `break` leaves the
    // `if`. The guard is the count itself for an unsigned count (a constant
    // one has none, below), and (i32.gt_s COUNT (i32.const 0))
    // for a signed one, so a negative count runs no pass. Past the guard the
    // count is above 0, so the step compares i unsigned, as the u32 it is:
    // whatever value the body assigns i, the next pass runs only while i + 1
    // (wrapping) is below the count.
    // The count is evaluated once, before the loop: a constant, or a variable
    // the body doesn't change, is read where it is used, and anything else is
    // kept in a scratch local.
    const constant = /^\(i32\.const (-?\d+)\)$/.exec(iterWat)
    const i = `$${valueName}`
    const steady = constant !== null || steadyRead(iterWat, `(local.tee ${i} )${body}`)
    const local = steady ? null : scratchLocal(ctx, 'i32')
    const count = local ? `(local.get ${local})` : iterWat
    const signed = iterType.kind === 'primitive' && RT.isSigned(iterType) && !(constant && Number(constant[1]) >= 0)
    const guard = signed ? `(i32.gt_s ${count} (i32.const 0))` : count
    const loop = `(loop $__next
    (block $continue
      ${body}
    )
    (br_if $__next (i32.lt_u (local.tee ${i} (i32.add (local.get ${i}) (i32.const 1))) ${count}))
  )`
    if (constant) {
      // A constant count has its guard decided: a count of 0 (or a negative
      // one) runs no pass and is nothing, and any other is the loop alone,
      // in a $break block where the body breaks.
      const n = BigInt(constant[1])
      if (signed ? n <= 0n : n === 0n) return ''
      const breaks = bodyBreaks
      return `(local.set ${i} (i32.const 0))
${breaks ? `(block $break\n  ${loop}\n)` : loop}`
    }
    return `${local ? `(local.set ${local} ${iterWat})\n` : ''}(local.set ${i} (i32.const 0))
(if $break ${guard} (then
  ${loop}
))`
  }

  // Element loop over a slice or *[N]T: a pointer walks from the first
  // element by the element's size, and each pass loads the element it is at
  // into the binding, so no element needs a bounds check (11.3). The pointer
  // is never compared with an end address that could wrap: a *[N]T walk is
  // tested after each pass for the pointer being at the end address N
  // elements on (`ne`, not `lt_u`), and a slice walk counts the elements it
  // has left. Each runs its number of passes from any start, whatever the
  // body assigns the index, and a walk that leaves memory traps at the first
  // element past it.
  const u = unwrap(iterType)
  const elemType = ctx.types.get(typeKey(stmt.binding.span.start, stmt.binding.kind))
  if (!elemType) throw new Error('for loop over an untyped iterable')
  // for &x in xs binds the address the walk is at: &xs[i], nothing loaded
  const address = !!stmt.binding.address && elemType.kind === 'pointer'
  const stride = address ? byteSize((elemType as RT.PointerRT).pointee) : byteSize(elemType)
  if (stride === null) throw new Error(`for loop over elements of unknown size: ${RT.typeToString(elemType)}`)
  const [ptr, end] = forLocals(stmt, ctx).map((name) => `$${name}`)
  const load = address ? `(local.get ${ptr})` : loadFromMemory(elemType, `(local.get ${ptr})`, ctx)
  const bind = stmt.binding.value === '_' ? ''
    : valueLocals.length === 1
    ? `(local.set $${valueLocals[0]} ${load})`
    : `${load}\n${[...valueLocals].reverse().map(n => `(local.set $${n})`).join('\n')}`
  const index = indexName ? `$${indexName}` : null
  // The index is set before the iterable is evaluated, which cannot read it.
  const startIndex = index ? `(local.set ${index} (i32.const 0))\n` : ''
  const stepIndex = index ? `\n    (local.set ${index} (i32.add (local.get ${index}) (i32.const 1)))` : ''
  const step = `(i32.add (local.get ${ptr}) (i32.const ${stride}))`
  const pointee = u.kind === 'pointer' ? unwrap(u.pointee) : null
  const size = pointee?.kind === 'array' ? pointee.sizes?.[0] : null

  // A range is walked from its start to its end, by what they are in its
  // slice: the element at each is at the slice's address plus it times its
  // size, and the index is how far it is from the start. There is a pass
  // where the start is before the end and, where the range is tested, it
  // fits. What the body changes is held from before it.
  const { range, tested } = elements
  if (range && !scope.iterable.continues && walksBounds(range)) {
    const own = [indexName, ...valueLocals].map((n) => `(local.set $${n} )`).join('')
    const holds: string[] = []
    const hold = (wat: string) => {
      if (CONSTANT.test(wat) || steadyRead(wat, own + body)) return wat
      const local = scratchLocal(ctx, 'i32')
      holds.push(`(local.set ${local} ${wat})`)
      return `(local.get ${local})`
    }
    const [base, last, start] = [hold(range.ptr), hold(range.end), index ? hold(range.start) : range.start]
    const at = elementAt(WAT, base, `(local.get ${ptr})`, stride)
    const element = address ? at : loadFromMemory(elemType, at, ctx)
    // The index and the start, summed, are the place in the slice
    const [i, from] = [`(local.get ${index})`, start].map((wat) => wat.replace(/[$().]/g, '\\$&'))
    const pass = !index ? body : body.replace(new RegExp(`\\(i32\\.add (?:${i} ${from}|${from} ${i})[\\u2000-\\u2008]*\\)`, 'g'), () => `(local.get ${ptr})`)
    return `${elements.setup.map((wat) => `${wat}\n`).join('')}(if $break ${tested ? fitsWalked(range) : isWalked(range)} (then
  ${holds.join('\n')}
  (local.set ${ptr} ${range.start})
  (loop $__next
    ${index ? `(local.set ${index} (i32.sub (local.get ${ptr}) ${start}))` : ''}
    ${stmt.binding.value === '_' ? '' : setRegisters({ names: valueLocals, global: false }, element)}
    (block $continue
      ${pass}
    )
    (br_if $__next (i32.ne (local.tee ${ptr} (i32.add (local.get ${ptr}) (i32.const 1))) ${last}))
  )
))`
  }

  // With an index, which the body cannot assign (Loop Variables), the walk
  // is the count loop over the index, each element at the first one's
  // address plus the index times its size: no pointer is stepped. The
  // address, and a slice's length, are read where they are when each is a
  // constant or a variable the body does not change, and are held in a
  // local otherwise.
  if (index && stride > 0 && (u.kind === 'slice' || (typeof size === 'number' && size > 0 && !RT.framedArray(u)))) {
    const parts = u.kind === 'slice' ? trySplitMultiValue(iterWat, 2) : [iterWat]
    const own = [index, ...valueLocals.map((n) => `$${n}`)].map((n) => `(local.set ${n} )`).join('')
    const kept = (wat: string) => CONSTANT.test(wat) || steadyRead(wat, own + body)
    const sets: string[] = []
    let base: string
    let count: string
    if (u.kind === 'slice' && !parts) {
      sets.push(iterWat, `(local.set ${end})`, `(local.set ${ptr})`)
      ;[base, count] = [`(local.get ${ptr})`, `(local.get ${end})`]
    } else {
      const [p, n] = parts!
      base = kept(p) && (n === undefined || !setsLocalOf(n, p)) ? p : `(local.get ${ptr})`
      if (base !== p) sets.push(`(local.set ${ptr} ${p})`)
      count = n === undefined ? `(i32.const ${size})` : kept(n) ? n : `(local.get ${end})`
      if (n !== undefined && count !== n) sets.push(`(local.set ${end} ${n})`)
    }
    const at = stride === 1 ? `(i32.add ${base} (local.get ${index}))` : `(i32.add ${base} (i32.mul (local.get ${index}) (i32.const ${stride})))`
    const element = address ? at : loadFromMemory(elemType, at, ctx)
    const bindAt = stmt.binding.value === '_' ? ''
      : valueLocals.length === 1 ? `(local.set $${valueLocals[0]} ${element})`
      : `${element}\n${[...valueLocals].reverse().map(n => `(local.set $${n})`).join('\n')}`
    const loop = `(loop $__next
    ${bindAt}
    (block $continue
      ${body}
    )
    (br_if $__next (i32.lt_u (local.tee ${index} (i32.add (local.get ${index}) (i32.const 1))) ${count}))
  )`
    const setup = `${startIndex}${sets.length ? `${sets.join('\n')}\n` : ''}`
    // A *[N]T with N above 0 has a first pass; a slice's length is tested
    if (u.kind !== 'slice') return `${setup}${bodyBreaks ? `(block $break\n  ${loop}\n)` : loop}`
    return `${setup}(if $break ${count} (then\n  ${loop}\n))`
  }

  if (u.kind === 'slice') {
    // The iterable leaves (ptr, len) on the stack. The length is tested once,
    // and then the elements left after each pass:
    //   S (local.set $left) (local.set $p)
    //   (if $break (local.get $left) (then (loop $__next
    //     BIND (block $continue BODY)
    //     (local.set $p (i32.add (local.get $p) (i32.const SIZE)))
    //     (br_if $__next (local.tee $left (i32.sub (local.get $left) (i32.const 1)))))))
    return `${startIndex}${iterWat}
(local.set ${end})
(local.set ${ptr})
(if $break (local.get ${end}) (then
  (loop $__next
    ${bind}
    (block $continue
      ${body}
    )
    (local.set ${ptr} ${step})${stepIndex}
    (br_if $__next (local.tee ${end} (i32.sub (local.get ${end}) (i32.const 1))))
  )
))`
  }

  if (RT.framedArray(u)) {
    // A terminated array is walked up to its first zero element, tested
    // before each pass, where the variable is set: each element is loaded
    // once, and the zero it has at the end is read by nothing.
    const { load: word, zero } = terminator(u)
    const tested = bind && !address ? `(local.tee $${valueLocals[0]} ${load})` : `(${word} (local.get ${ptr}))`
    return `${startIndex}(local.set ${ptr} ${iterWat})
(block $break
  (loop $__next
    (br_if $break (${zero} ${tested}))${bind && address ? `\n    ${bind}` : ''}
    (block $continue
      ${body}
    )
    (local.set ${ptr} ${step})${stepIndex}
    (br $__next)
  )
)`
  }
  const count = size
  if (typeof count !== 'number') throw new Error(`cannot iterate over ${RT.typeToString(u)}`)
  // A *[0]T has no element: the index is set and the pointer evaluated, as
  // in any walk, and there is no pass.
  if (count === 0) return `${startIndex}(drop ${iterWat})`
  // Elements of no bytes (the rows of a *[2x0]u8) are all at one address:
  // the walk counts its passes down instead.
  if (stride === 0) {
    return `${startIndex}(local.set ${ptr} ${iterWat})
(local.set ${end} (i32.const ${count}))
(block $break
  (loop $__next
    ${bind}
    (block $continue
      ${body}
    )${stepIndex}
    (br_if $__next (local.tee ${end} (i32.sub (local.get ${end}) (i32.const 1))))
  )
)`
  }
  // Any other *[N]T has a pass, so the walk is tested after each one:
  //   (local.set $p P) (local.set $end (i32.add (local.get $p) (i32.const N*SIZE)))
  //   (block $break (loop $__next
  //     BIND (block $continue BODY)
  //     (br_if $__next (i32.ne (local.tee $p (i32.add (local.get $p) (i32.const SIZE))) (local.get $end)))))
  return `${startIndex}(local.set ${ptr} ${iterWat})
(local.set ${end} (i32.add (local.get ${ptr}) (i32.const ${count * stride})))
(block $break
  (loop $__next
    ${bind}
    (block $continue
      ${body}
    )${stepIndex}
    (br_if $__next (i32.ne (local.tee ${ptr} ${step}) (local.get ${end})))
  )
)`
}

function branchToWat(stmt: AST.BreakStmt | AST.ContinueStmt, ctx: CodegenContext): string {
  const { label, frames } = branchTarget(stmt, ctx)
  const deferred = deferredToWat(ctx, frames)
  if (stmt.when) {
    const cond = exprToWat(stmt.when, ctx)
    return deferred ? `(if ${cond} (then ${deferred} (br ${label})))` : `(br_if ${label} ${cond})`
  }
  return deferred ? `${deferred} (br ${label})` : `(br ${label})`
}

// === Body/Block Codegen ===

function bodyToWat(body: AST.FuncBody, ctx: CodegenContext, valueContext = false, fallthrough = ''): string {
  // Each block collects its own deferred expressions and runs them, newest
  // first, when control falls off its end (after a value, which stays on the stack).
  if (!ctx.deferFrames) ctx.deferFrames = []
  const frames = ctx.deferFrames
  frames.push({ defers: [] })
  // A let is seen to the end of its block (3.3): after it, its name is what
  // it was before, also where the block is a defer's, emitted again later.
  // What the block's lets changed is noted (enterDeclared) and put back.
  ctx.blockNames ??= []
  const outside = new Map<string, string[] | undefined>()
  ctx.blockNames.push(outside)
  try {
    // Where nothing takes an arrow body's value, as in a loop, it is dropped.
    if (body.kind === 'ArrowBody') {
      return marked(valueContext ? exprToWat(body.expr, ctx) : discardedExprToWat(body.expr, ctx), body.expr)
    }
    // A terminating prefix has no tail value, even with more source
    // statements after it. Mark that stack polymorphism for wasm as well.
    const written = (s: AST.Statement, c: CodegenContext): string => {
      const after = c.after
      c.after = () => body.stmts.slice(body.stmts.indexOf(s) + 1)
      try {
        // (the break that ends a while let is of its test, in whose mark it is)
        return s.kind === 'BreakStmt' && s.implied ? stmtToWat(s, c) : marked(stmtToWat(s, c), s)
      } finally {
        c.after = after
      }
    }
    if (valueContext && blockTerminates(body.stmts, ctx)) {
      return [...body.stmts.map(s => written(s, ctx)), '(unreachable)'].join('\n')
    }
    if (!valueContext || body.stmts.length === 0) {
      const out = body.stmts.map((s) => written(s, ctx))
      // A block that ends in an unconditional exit already ran its defers there.
      const last = body.stmts.at(-1)
      const exits = (last?.kind === 'ReturnStmt' || last?.kind === 'BreakStmt' || last?.kind === 'ContinueStmt') && !last.when
      if (!exits) out.push(fallthrough, deferredToWat(ctx, 1))
      return out.filter(Boolean).join('\n')
    }
    const init = body.stmts.slice(0, -1).map((s) => written(s, ctx))
    const last = body.stmts[body.stmts.length - 1]
    if (last.kind === 'ExpressionStmt') {
      init.push(marked(exprToWat(last.expr, ctx), last))
    } else {
      init.push(written(last, ctx))
    }
    init.push(deferredToWat(ctx, 1))
    // A valueless branch that can fall through structurally must trap,
    // possibly in a defer. Run the normal block exit before marking it.
    if (last.kind !== 'ExpressionStmt') init.push('(unreachable)')
    return init.filter(Boolean).join('\n')
  } finally {
    frames.pop()
    ctx.blockNames.pop()
    for (const [name, names] of outside) {
      if (names) ctx.locals.set(name, names)
      else ctx.locals.delete(name)
      blockWork.restored++
    }
  }
}

// === Function Codegen ===

export function funcToWat(
  decl: AST.FuncDecl,
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }> = new Map(),
  nameMap?: Map<string, string>,
  watName?: string,
  extraSymbols?: Map<string, CheckSymbol>,
  dataSectionSize?: number,
): string {
  const write = (shallow: boolean) => funcToWatOnce(decl, checkResult, literalRefs, nameMap, watName, extraSymbols, dataSectionSize, shallow)
  // Code nested deeper than MAX_NESTED_DEPTH, as chains of tests in loops
  // or in one another's arms can be, is written again with each chain in the
  // form that nests less: the depth that counts is the function's.
  const written = write(false)
  let wat = unsplice(written)
  const shallow = controlDepth(wat) > MAX_NESTED_DEPTH || nestingOf(wat) > MAX_NESTING ? write(true) : null
  if (shallow !== null) wat = unsplice(shallow)
  const name = checkResult.funcNames.get(decl) ?? decl.ident ?? 'anonymous'
  checkNesting(wat, `function '${name}'`, scratchId(decl.span.start))
  // (marks.ts reads past the blocks of calls put in, whose marks hold for
  // what is in them)
  return marks ? marked(shallow ?? written, decl) : wat
}

function funcToWatOnce(
  decl: AST.FuncDecl,
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }>,
  nameMap: Map<string, string> | undefined,
  watName: string | undefined,
  extraSymbols: Map<string, CheckSymbol> | undefined,
  dataSectionSize: number | undefined,
  shallow: boolean,
): string {
  const ctx = createContext(checkResult, literalRefs, nameMap, dataSectionSize)
  ctx.shallow = shallow
  if (extraSymbols) {
    for (const [k, v] of extraSymbols) ctx.symbols.set(k, v)
  }
  const name = checkResult.funcNames.get(decl) ?? decl.ident ?? 'anonymous'

  // Get function type from checker. A nested function's is its own, and it
  // takes the variables it captures after its parameters and gives back those
  // it writes (N21, N22, N30).
  const nestedInfo = checkResult.nested.get(decl)
  // A function is the one it declares, not the last of its name (funcSyms)
  const funcType = nestedInfo ? nestedInfo.sym : checkResult.funcSyms?.get(decl) ?? checkResult.symbols.get(name)
  if (!funcType || funcType.kind !== 'func') {
    throw new Error(`Function ${name} not found in symbols`)
  }
  const captured = nestedInfo

  // Flatten parameters
  const params: string[] = []
  const paramTypes = funcType.type.params
  for (const param of paramTypes) {
    const paramName = param.name
    // A parameter without a name is there to match a signature: it takes its
    // wasm params, which nothing reads.
    const wasmTypes = typeToWasm(param.type)
    if (!paramName) {
      for (const t of wasmTypes) params.push(`(param ${t})`)
      continue
    }
    // A struct or slice param is a wasm param per part, named like a local's.
    const names = claimLocals(ctx, paramName, param.type, null)
    for (const [i, n] of names.entries()) params.push(`(param $${n} ${wasmTypes[i]})`)
    ctx.params.set(paramName, names)
  }
  // A parameter for each register of each captured variable, named as the
  // variable's locals are. The body names it as the variable it is. Each is its own owner (the variable's identity, N30): a variable of the
  // same name in the body (a generic's parameter, let or loop
  // variable, or another function's capture) never shares its register, and
  // the later claim takes a prefixed name (`$_1_n`).
  ctx.captureRegs = new Map()
  for (const v of captured?.captures ?? []) {
    const wasmTypes = typeToWasm(v.type)
    const names = claimLocals(ctx, v.name, v.type, null, false, `capture${v.id} `, true)
    for (const [i, n] of names.entries()) params.push(`(param $${n} ${wasmTypes[i]})`)
    ctx.captureRegs.set(v.id, names)
    ctx.params.set(v.name, names)
  }

  // Flatten returns. The variables written are results after its own.
  const ownReturnTypes = funcType.type.returns.flatMap((r) => typeToWasm(r.type))
  const writes = captured?.writes ?? []
  const returnTypes = [...ownReturnTypes, ...writes.flatMap((v) => typeToWasm(v.type))]
  const resultStr = returnTypes.length > 0 ? `(result ${returnTypes.join(' ')})` : ''
  ctx.writesBack = writes.flatMap((v) => ctx.captureRegs?.get(v.id) ?? []).map((n) => `(local.get $${n})`).join(' ')

  const results = decl.body.kind === 'Block' ? funcType.type.returns.filter(r => r.name) : []
  const locals = collectLocals(decl.body, ctx, checkResult, results)
  ctx.resultGets = results.flatMap(r => ctx.locals.get(r.name as string) ?? []).map(n => `(local.get $${n})`).join(' ')

  // Deduplicate: skip locals that collide with params or earlier locals
  const seen = new Set<string>()
  for (const [, names] of ctx.params) for (const n of names) seen.add(n)
  const dedupedLocals = locals.filter(l => {
    if (seen.has(l.name)) return false
    seen.add(l.name)
    return true
  })
  ctx.localNames = seen
  const implicit = results.length && decl.body.kind === 'Block' && !blockTerminates(decl.body.stmts, ctx, 'assignment')
  // A return that ends the body leaves its value where the body ends, as a
  // named result's value is left there: what falls off the end of a wasm
  // function is its result, so neither needs a (return) (#605)
  const lastStmt = decl.body.kind === 'Block' ? decl.body.stmts.at(-1) : undefined
  ctx.tailReturn = lastStmt?.kind === 'ReturnStmt' && !lastStmt.when ? lastStmt : null
  const body = bodyToWat(decl.body, ctx, decl.body.kind === 'ArrowBody', implicit ? ctx.resultGets : '')
  // A block with explicit returns cannot fall through. Tell the wasm validator,
  // which cannot tell that a loop without a break never falls through.
  // A nested block with only captured writes can fall through: the variables
  // it writes are then left after its own results, as a return leaves them.
  let epilogue = ctx.writesBack
  if (ctx.tailReturn) epilogue = ''
  else if (decl.body.kind === 'Block' && returnTypes.length > 0) {
    epilogue = ownReturnTypes.length && !implicit ? '(unreachable)' : ctx.writesBack
  }

  // What a host passes is checked where it comes in, in the function it
  // calls, which then calls this one (entryWrapper): a call from inside
  // checks nothing
  const entry = hostEntered.has(decl) ? entryWrapper(watName ?? name, paramTypes.map((p) => p.type), funcType.type.returns.map((r) => r.type)) : null
  const localStr = declareUsedLocals(placeSpliced(dedupedLocals, ctx.scratch ?? []), `${body}\n${epilogue}`, '\n  ')
  const paramsStr = params.join(' ')
  const emitName = watName ?? name
  return `(func $${emitName} ${paramsStr} ${resultStr}
  ${localStr}
  ${body}
  ${epilogue}
)${entry ? `\n${entry}` : ''}`
}

// The function the host calls for an exported function `name` whose
// parameters are checked where they come in (hostChecks): it checks them,
// by the indices of their wasm values, and calls the function. Null where
// nothing is checked, and the host calls the function itself. Its name is
// the function's and `%entry`, which no other name holds (hostWrapper).
function entryWrapper(name: string, params: ResolvedType[], returns: ResolvedType[]): string | null {
  let index = 0
  const checks = params.flatMap((p) => {
    const count = typeToWasm(p).length
    const names = Array.from({ length: count }, (_, i) => String(index + i))
    index += count
    return hostChecks(p, names)
  })
  return crossing(`${name}%entry`, name, params, returns, checks, false)
}

// The exported functions, whose parameters come from a host: the entry
// module's, the only ones the wasm exports (a library's export is called
// from inside), marked anew for each module or program compiled
let hostEntered = new WeakSet<AST.FuncDecl>()

// The checks of a value from a host, given the locals its wasm values are
// in and their wasm types (type-system 5.12, 5.20): a plain pointer is not
// address 0, and what each pointer and slice it holds points at lies in
// memory, its end worked out in 64 bits. A none is not checked. One in the
// payload of an enum, at any depth, is checked where its variant is the one
// the tag names: another variant's values may be anything there. Its slot
// may be an i64 one, the i32 extended. With --check-host (checkHost) each
// value is also checked to be of its type (outOfType), and an enum's tag to
// be one of its variants'. `made`: the checks of each enum whose tag is in a
// local, as several variants may hold it there.
function hostChecks(type: ResolvedType, names: string[], kinds: string[] = typeToWasm(type), made = new Map<string, Map<RT.EnumRT, string[]>>()): string[] {
  const out: string[] = []
  let at = 0
  const get = (i: number): string => (kinds[i] === 'i64' ? `(i32.wrap_i64 (local.get ${names[i]}))` : `(local.get ${names[i]})`)
  const memory = '(i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))'
  // Whether `bytes` from the address at `address` go past the end of memory
  const outside = (address: number, bytes: string): string => `(i64.gt_u (i64.add (i64.extend_i32_u ${get(address)}) ${bytes}) ${memory})`
  const trap = (test: string): string => `(if ${test} (then (unreachable)))`
  const walk = (t: ResolvedType): void => {
    const u = unwrap(t)
    if (u.kind === 'enum') {
      // Its slots, after the tag, hold the payload of the variant it is
      // in locals of the widths they have here (an outer enum's slots may
      // be wider than its own)
      const slots = RT.enumSlots(u)
      const rest = names.slice(at + 1, at + 1 + slots.length)
      const restKinds = kinds.slice(at + 1, at + 1 + slots.length)
      const here = made.get(names[at]) ?? new Map<RT.EnumRT, string[]>()
      made.set(names[at], here)
      const before = here.get(u)
      if (before) {
        out.push(...before)
        at += 1 + slots.length
        return
      }
      // With --check-host its tag is one a variant has, and the payload of
      // that variant is checked as any value is: the one variant's of an
      // enum of one, with no compare, its tag being 0 once checked
      const tag = checkHost ? [trap(u.variants.length === 1 ? get(at) : `(i32.ge_u ${get(at)} (i32.const ${u.variants.length}))`)] : []
      const each = u.variants.map((v) => hostChecks(RT.tuple((v.fields ?? []).map((f) => ({ ...f }))), rest, restKinds, made))
      const checks = [...tag, ...byVariant(each, get(at), checkHost)]
      here.set(u, checks)
      out.push(...checks)
      at += 1 + slots.length
      return
    }
    if (u.kind === 'tuple') {
      for (const f of u.fields) walk(f.type)
      return
    }
    if (u.kind === 'array' && RT.isValueArray(u)) {
      for (let i = 0; i < (u.sizes?.[0] as number); i++) walk(u.element)
      return
    }
    // A slice's elements lie in memory, at most 4 GiB - 1 bytes of them;
    // a ?[]T's where it is not none (its address 0)
    const element = u.kind === 'slice' ? byteSize(u.element) : null
    if (u.kind === 'slice' && element !== null) {
      const bytes = element === 1 ? `(i64.extend_i32_u ${get(at + 1)})` : `(i64.mul (i64.extend_i32_u ${get(at + 1)}) (i64.const ${element}))`
      const big = element > 1 ? ` ${trap(`(i64.gt_u ${bytes} (i64.const 0xFFFFFFFF))`)}` : ''
      // A plain one at address 0 is only the empty one: its first element
      // would have the address of none
      const atZero = `(i32.and (i32.eqz ${get(at)}) (i32.ne ${get(at + 1)} (i32.const 0)))`
      const checks = `${trap(u.optional ? outside(at, bytes) : `(i32.or ${atZero} ${outside(at, bytes)})`)}${big}`
      out.push(u.optional ? `(if ${get(at)} (then ${checks}))` : checks)
    }
    // A plain pointer is not address 0, and what it points at lies in
    // memory: one value, or N of them (a many-pointer's and a *[!]T's
    // extent is not known). A ?*T only where it is present.
    if (u.kind === 'pointer') {
      const extent = byteSize(u.pointee)
      const past = extent === null ? null : outside(at, `(i64.const ${extent})`)
      if (u.optional && past) out.push(`(if ${get(at)} (then ${trap(past)}))`)
      if (!u.optional) out.push(trap(past ? `(i32.or (i32.eqz ${get(at)}) ${past})` : `(i32.eqz ${get(at)})`))
    }
    if (checkHost && u.kind === 'primitive') {
      const test = outOfType(u, (i) => (typeToWasm(u)[i] === 'i64' ? `(local.get ${names[at + i]})` : get(at + i)))
      if (test) out.push(trap(test))
    }
    at += typeToWasm(u).length
  }
  walk(type)
  return out
}

// Whether a value from the host is checked to be of its type (--check-host,
// reference: What the host sees): set anew for each module or program compiled
let checkHost = false

// The test that a number or bool held in registers, each read by `get`, is
// not a value of its type, or null where every bit pattern is one: a u8 or
// u16 above its largest value, an i8 or i16 that is not its own sign
// extension, a bool that is neither 0 nor 1, and a ranged integer at or
// above its bound, a wide one compared word by word from the most
// significant. Where the largest value is 0 (a u32#1) the value is the
// test; the words of a wide one that must be 0 together are OR-ed and
// compared once.
function outOfType(u: RT.PrimitiveRT, get: (i: number) => string): string | null {
  if (u.name === 'i8' || u.name === 'i16') return `(i32.ne ${get(0)} (i32.extend${u.name.slice(1)}_s ${get(0)}))`
  const bits = u.name === 'bool' ? 1 : RT.isUnsigned(u) ? Number(u.name.slice(1)) : 0
  if (bits === 0) return null
  const largest = (u.max ?? 1n << BigInt(bits)) - 1n
  if (bits <= 32) return largest === 0n ? get(0) : largest < 0xFFFFFFFFn ? `(i32.gt_u ${get(0)} (i32.const ${largest}))` : null
  const words = bits / 64
  const word = (j: number): bigint => (largest >> BigInt(64 * j)) & 0xFFFFFFFFFFFFFFFFn
  // Whether words j down to 0 are above the largest value's
  const above = (j: number): string | null => {
    const m = word(j)
    const v = get(j)
    if (m === 0n) {
      // Words j down to k are 0 in the largest value: any of them that is
      // not is above it
      let k = j
      while (k > 0 && word(k - 1) === 0n) k--
      const ored = Array.from({ length: j - k }, (_, i) => get(j - i)).reduceRight((acc, w) => `(i64.or ${w} ${acc})`, get(k))
      const nonzero = `(i64.ne ${ored} (i64.const 0))`
      const rest = k === 0 ? null : above(k - 1)
      return rest ? `(i32.or ${nonzero} ${rest})` : nonzero
    }
    if (j === 0) return m === 0xFFFFFFFFFFFFFFFFn ? null : `(i64.gt_u ${v} (i64.const ${m}))`
    const rest = above(j - 1)
    if (m === 0xFFFFFFFFFFFFFFFFn) return rest ? `(i32.and (i64.eq ${v} (i64.const ${m})) ${rest})` : null
    const over = `(i64.gt_u ${v} (i64.const ${m}))`
    return rest ? `(i32.or ${over} (i32.and (i64.eq ${v} (i64.const ${m})) ${rest}))` : over
  }
  return above(words - 1)
}

// The nested functions a function or a test declares, in the order they are
// declared, each followed by its own (N20): after the function that
// declares them.
function nestedToWat(
  owner: AST.FuncDecl | AST.TestDecl,
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }>,
  nameMap: Map<string, string> | undefined,
  dataSectionSize: number | undefined,
  extraSymbols?: Map<string, CheckSymbol>,
): string[] {
  const out: string[] = []
  for (const decl of checkResult.nestedOf.get(owner) ?? []) {
    const info = checkResult.nested.get(decl)
    if (!info) continue
    const watName = nameMap?.get(info.path) ?? info.path
    out.push(funcToWat(decl, checkResult, literalRefs, nameMap, watName, extraSymbols, dataSectionSize))
    out.push(...nestedToWat(decl, checkResult, literalRefs, nameMap, dataSectionSize, extraSymbols))
  }
  return out
}

// The wasm locals (or params) a variable is held in. A variable of one wasm
// value is its own name; one of several has a local per part, named after
// the variable and the part (`p_x`, `s_ptr`, `t_0`). Two variables can ask
// for one name: a struct `a` with a field `x` and a variable `a_x`, or two
// `if let` bindings of one name and different types. A name goes to the
// first variable that asks for it in the function (params, then the body in
// order), and is shared only by another variable of the
// same name whose part there has the same wasm type, as the variables of two
// loops of `i` are. Any other variable gets all its names with a prefix,
// `_1_`, `_2_`, ...: no identifier starts with `_`, and the compiler's own
// locals start with `__`. So the names depend on the function alone.
// `locals` gets a declaration for each name that is new. With `plainIfOne`,
// a value of one wasm value is the variable's own name even where it is a
// part (a struct of one field), as a `let` and an `if let`
// have always named it.
//
// An `if let` binding shares a name only with another `if let` binding
// (`kind`). No two variables of one name are seen in one place (the
// checker refuses a `for` or `if let` binding the name of a
// variable its body sees), so variables that share a local are never live
// at once.
function claimLocals(
  ctx: Pick<CodegenContext, 'claimed'>, name: string, type: ResolvedType, locals: LocalDecl[] | null, plainIfOne = false, kind = '', alone = false,
): string[] {
  // (a name of no type is said by the checker, and never compiled)
  if (isRefusedType(type)) throw new Error(`'${name}' has no type`)
  ctx.claimed ??= new Map()
  const claimed = ctx.claimed
  const flat = flattenType(type)
  const parts = flat.length === 1 && (flat[0].suffix === '' || plainIfOne)
    ? [{ suffix: '', wasmType: flat[0].wasmType }]
    : flat.map((f, i) => ({ suffix: f.suffix || String(i), wasmType: f.wasmType }))
  const owners = parts.map((p) => `${kind}${name} ${p.suffix} ${p.wasmType}`)
  // A variable of its own (`alone`: its `kind` is no other's) is refused every prefix where a name it
  // would have, one an earlier name of its own does not move (see apart), is
  // taken, and names are only ever taken: the prefixes refused to the last
  // variable of its own of this name and these parts, and the one it took,
  // are refused to this one. It starts after them, so that the variables of
  // one name in many blocks each find theirs at once.
  const own = alone && parts.length > 0
  const shape = `${name} ${parts.map((p) => p.suffix).join(' ')}`
  const taken = own ? ownTaken.get(claimed) ?? { next: new Map(), names: new Map() } : null
  if (taken) ownTaken.set(claimed, taken)
  // Asked again, it has the names it took.
  const before = taken?.names.get(`${kind}\n${shape}`)
  if (before) return [...before]
  for (let n = taken?.next.get(shape) ?? 0; ; n++) {
    blockWork.probes++
    const prefix = n === 0 ? '' : `_${n}_`
    const names = parts.map((p) => `${prefix}${name}${p.suffix ? `_${p.suffix}` : ''}`)
    // Two parts of one variable can be named alike: a field `x_y`, and the
    // field `y` of a field `x`. The later one takes the next prefix whose
    // name is free, or is the same part's of a variable like this one.
    apart(names, n, (i, k) => {
      const w = `_${k}_${name}_${parts[i].suffix}`
      return !claimed.has(w) || claimed.get(w) === owners[i] ? w : null
    })
    if (names.some((w, i) => claimed.has(w) && claimed.get(w) !== owners[i])) continue
    names.forEach((w, i) => {
      if (claimed.has(w)) return
      claimed.set(w, owners[i])
      locals?.push({ name: w, type: parts[i].wasmType })
    })
    taken?.next.set(shape, n + 1)
    taken?.names.set(`${kind}\n${shape}`, names)
    return names
  }
}

// For each function's names (CodegenContext.claimed), the first prefix a
// variable of its own of a name and its parts may take, and the names each
// such variable took (see claimLocals)
const ownTaken = new WeakMap<Map<string, string>, { next: Map<string, number>; names: Map<string, string[]> }>()

// Gives each of `names` that an earlier one has already the first name
// `candidate(i, k)` offers, for k from n + 1 on, that is free: that none of
// `names` has, and that the candidate does not refuse (null). In time linear
// in the names, which can be as many as the registers of a large value.
function apart(names: string[], n: number, candidate: (i: number, k: number) => string | null): void {
  const count = new Map<string, number>()
  for (const w of names) count.set(w, (count.get(w) ?? 0) + 1)
  const earlier = new Set<string>(names.slice(0, 1))
  for (let i = 1; i < names.length; i++) {
    for (let k = n + 1; earlier.has(names[i]); k++) {
      const w = candidate(i, k)
      if (w === null || count.has(w)) continue
      const left = (count.get(names[i]) ?? 1) - 1
      if (left > 0) count.set(names[i], left)
      else count.delete(names[i])
      count.set(w, 1)
      names[i] = w
    }
    earlier.add(names[i])
  }
}

// Compiles `emit` with `name` standing for the locals of a binding that only
// a branch sees, and the name as it was outside.
function withBinding<T>(ctx: CodegenContext, name: string, names: string[] | undefined, emit: () => T): T {
  if (!names) return emit()
  const outside = ctx.locals.get(name)
  ctx.locals.set(name, names)
  try {
    return emit()
  } finally {
    if (outside) ctx.locals.set(name, outside)
    else ctx.locals.delete(name)
  }
}

// Local declarations, leaving out compiler scratch locals (named __...) that
// the code never uses.
function declareUsedLocals(locals: LocalDecl[], code: string, sep: string): string {
  const used = new Set(code.match(/\$[\w.+-]+/g) ?? [])
  return locals
    .filter(l => (!l.result && !l.name.startsWith('__')) || used.has(`$${l.name}`))
    .map(l => `(local $${l.name} ${l.type})`)
    .join(sep)
}

interface LocalDecl {
  result?: boolean
  name: string
  type: string
  // Where, in the source, the local is declared as a `let` written there
  // would be: after a `let`'s value, at the start of any other statement.
  // An inline function's local, put in at a call, is declared at the call,
  // and `spliced` (placeSpliced).
  at?: number
  spliced?: true
}

// The locals of a function: those an inline function put in at a call has
// (`spliced`) go where `let`s written at the call would, so that the
// locals of each type lie together as they would by hand; the other scratch
// locals after all.
function placeSpliced(locals: LocalDecl[], scratch: LocalDecl[]): LocalDecl[] {
  const out = [...locals]
  const after: LocalDecl[] = []
  // Each call's locals in their order, after those of a call before it
  const placed = new Map<number, number>()
  for (const l of scratch) {
    if (!l.spliced || l.at === undefined) {
      after.push(l)
      continue
    }
    let i = placed.get(l.at) ?? out.findIndex((o) => !o.spliced && o.at !== undefined && o.at > (l.at as number))
    if (i < 0) i = out.length
    out.splice(i, 0, l)
    placed.set(l.at, i + 1)
    for (const [at, j] of placed) if (at !== l.at && j > i) placed.set(at, j + 1)
  }
  return [...out, ...after]
}

function collectLocals(
  body: AST.FuncBody,
  ctx: CodegenContext,
  checkResult: TypeCheckResult,
  results: ResolvedField[] = [],
): LocalDecl[] {
  const locals: LocalDecl[] = []
  // Claim a result at its first assignment, in the same order as a let.
  // A function using only explicit returns needs no result registers.
  const unclaimed = new Map(results.map(r => [r.name as string, r.type]))
  function claimResult(name: string) {
    const type = unclaimed.get(name)
    if (!type) return
    unclaimed.delete(name)
    const start = locals.length
    ctx.locals.set(name, claimLocals(ctx, name, type, locals, true))
    for (let i = start; i < locals.length; i++) locals[i].result = true
  }

  // A variable `stmt` declares: its locals, which its name stands for from
  // `stmt` on when the code is emitted (enterDeclared). A `let` is seen to
  // the end of its block (3.3), so two blocks can each declare a variable of
  // one name, and its name stands for the one declared last before the code
  // that names it. A `for`'s names stand for its variables in its body only
  // (forToWat): the checker refuses them the name of anything the body sees,
  // and after the loop the name can be a `let`'s or another loop's.
  function declare(stmt: AST.LetStmt | AST.ForStmt, name: string, names: string[]) {
    ctx.declared ??= new Map()
    const declared = ctx.declared.get(stmt)
    if (declared) declared.push([name, names])
    else ctx.declared.set(stmt, [[name, names]])
    if (stmt.kind === 'LetStmt') ctx.locals.set(name, names)
  }

  // Declare locals for each element of a tuple pattern, and for the elements
  // of an element that is a tuple pattern itself.
  function declarePattern(stmt: AST.LetStmt, pattern: AST.TuplePattern, tupleType: RT.TupleRT) {
    for (const [position, elem] of pattern.elements.entries()) {
      // Named elements find their field by name, positional ones by position.
      const field = elem.kind === 'named'
        ? RT.fieldNamed(tupleType.fields, elem.field)
        : tupleType.fields[position]
      if (!field) continue
      if (elem.kind === 'positional' && elem.pattern.kind === 'TuplePattern') {
        const inner = unwrap(field.type)
        if (inner.kind === 'tuple') declarePattern(stmt, elem.pattern, inner)
        continue
      }
      const name = elem.kind === 'named' ? elem.binding ?? elem.field : (elem.pattern as AST.IdentPattern).name
      if (name === '_') continue
      // Multi-value fields (slices, tuples) flatten like lets: rest_ptr, rest_len.
      declare(stmt, name, claimLocals(ctx, name, field.type, locals))
    }
  }

  // Each local is marked where it is declared, by its innermost statement
  function visitStmt(stmt: AST.Statement) {
    const before = locals.length
    visitStmtLocals(stmt)
    const at = stmt.kind === 'LetStmt' ? stmt.span.end : stmt.span.start
    for (let i = before; i < locals.length; i++) locals[i].at ??= at
  }

  function visitStmtLocals(stmt: AST.Statement) {
    if (stmt.kind === 'LetStmt') {
      if (stmt.pattern.kind === 'IdentPattern' && stmt.pattern.name === '_') {
        // _ has no local: its value is dropped
      } else if (stmt.pattern.kind === 'IdentPattern') {
        const name = stmt.pattern.name
        // Type is stored at pattern offset, not statement offset
        const type = checkResult.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
        if (!type) {
          throw new Error(`Missing type for local '${name}' at offset ${stmt.pattern.span.start}`)
        }
        declare(stmt, name, claimLocals(ctx, name, type, locals, true))
      } else if (stmt.pattern.kind === 'TuplePattern') {
        // Get the overall tuple type from the pattern
        const tupleType = checkResult.types.get(typeKey(stmt.pattern.span.start, stmt.pattern.kind))
        if (!tupleType || tupleType.kind !== 'tuple') {
          throw new Error(`Missing or invalid tuple type for pattern at offset ${stmt.pattern.span.start}`)
        }

        declarePattern(stmt, stmt.pattern, tupleType)
      }
    }
    // Recurse into nested blocks
    if (stmt.kind === 'WhileStmt') {
      visitExpr(stmt.condition)
      visitBody(stmt.body)
    }
    if (stmt.kind === 'LoopStmt' || stmt.kind === 'DoStmt') {
      visitBody(stmt.body)
    }
    if (stmt.kind === 'ForStmt') {
      visitExpr(stmt.iterable)
      // The loop's variables, seen in its body only. Multi-value elements
      // (slices, tuples) flatten like lets.
      const bindingType = ctx.types.get(typeKey(stmt.binding.span.start, stmt.binding.kind))
      // A loop's _ is a variable of its own all the same (a count loop
      // counts in it), shared with no other loop's.
      const own = (name: string) => (name === '_' ? `for ${stmt.span.start} ` : '')
      // An element that is _ is not loaded, and has no local (an index
      // that is _ is counted in its own).
      if (bindingType && !(stmt.binding.value === '_' && elementLoop(stmt, ctx))) declare(stmt, stmt.binding.value, claimLocals(ctx, stmt.binding.value, bindingType, locals, false, own(stmt.binding.value), stmt.binding.value === '_'))
      if (stmt.binding.index) declare(stmt, stmt.binding.index, claimLocals(ctx, stmt.binding.index, RT.primitive('u32'), locals, false, own(stmt.binding.index), stmt.binding.index === '_'))
      // An element loop's pointer, and the end address of a *[N]T walk or the
      // elements a slice walk has left (a count loop uses neither).
      for (const name of forLocals(stmt, ctx)) locals.push({ name, type: 'i32' })
      visitBody(stmt.body)
    }
    // Handle expression statements that may contain if expressions
    if (stmt.kind === 'ExpressionStmt' || stmt.kind === 'DeferStmt' || stmt.kind === 'AssertStmt') {
      visitExpr(stmt.expr)
    }
    // Handle assignment statements that may have if expressions on the right side
    if (stmt.kind === 'AssignmentStmt') {
      if (stmt.target.kind === 'IdentExpr') claimResult(stmt.target.name)
      visitExpr(stmt.value)
      if (stmt.target.kind === 'SliceExpr') {
        // Range assignment: the range's own scratch locals, plus the
        // destination and (for wide fills) the value.
        const uid = scratchId(stmt.target.span.start)
        const range = checkResult.exprTypes.get(stmt.target)
        const elem = range && (range as { element?: ResolvedType }).element
        locals.push({ name: `__bulk_p_${uid}`, type: 'i32' }, { name: `__bulk_n_${uid}`, type: 'i32' })
        if (elem && typeToWasm(elem).length === 1) locals.push({ name: `__bulk_v_${uid}`, type: typeToWasm(elem)[0] })
      }
      // An index or a range in the target can need scratch locals of its own.
      if (stmt.target.kind === 'MemberExpr' || stmt.target.kind === 'IndexExpr' || stmt.target.kind === 'SliceExpr') {
        visitExpr(stmt.target)
      }
    }
    if (stmt.kind === 'PatternAssign' && unclaimed.size) {
      for (const { name } of setPatternNames(stmt.pattern)) claimResult(name)
    }
    // Handle let and set statements that may have coalesce/if expressions in value
    if ((stmt.kind === 'LetStmt' || stmt.kind === 'PatternAssign') && stmt.value) {
      visitExpr(stmt.value)
    }
    if (stmt.kind === 'ReturnStmt' && stmt.value) {
      visitExpr(stmt.value)
    }
    if ((stmt.kind === 'ReturnStmt' || stmt.kind === 'BreakStmt' || stmt.kind === 'ContinueStmt') && stmt.when) {
      visitExpr(stmt.when)
    }
  }

  // The locals of the names a variant pattern binds, each of its field's
  // type: seen in its arm or branch only.
  function patternLocals(pattern: AST.LetPattern, kind: string) {
    if (pattern.kind !== 'constructor') return
    for (const part of pattern.elements) {
      const binding = partBinding(part)
      const type = binding && checkResult.types.get(typeKey(binding.at, 'Binding'))
      if (!binding || !type) continue
      ctx.patternLocals ??= new Map()
      ctx.patternLocals.set(binding.at, claimLocals(ctx, binding.name, type, locals, true, kind))
    }
  }

  // The locals of an `if let` or `elif let` branch: its binding's, and the
  // scratch locals its test uses.
  function ifLetLocals(arm: AST.IfExpr | AST.ElifBranch) {
    if (arm.pattern?.kind === 'constructor') patternLocals(arm.pattern, 'if let ')
    if (arm.pattern?.kind !== 'binding') return
    const elemType = checkResult.types.get(typeKey(arm.condition.span.start, 'IfLetBinding'))
    if (!elemType) return
    // The binding's locals, seen in the then-branch only (ifLetArm):
    // after it, its name can be another variable's.
    ctx.bindings ??= new Map()
    ctx.bindings.set(arm, arm.pattern.name === '_' ? [] : claimLocals(ctx, arm.pattern.name, elemType, locals, true, 'if let '))
    const uid = scratchId(arm.span.start)
    if (ungroup(arm.condition).kind === 'IndexExpr') {
      // Temporary locals for bounds checking
      locals.push({ name: `__iflet_idx_${uid}`, type: 'i32' })
      ctx.locals.set(`__iflet_idx_${uid}`, [`__iflet_idx_${uid}`])
    }
    // Temporary locals for null check
    locals.push({ name: `__iflet_ptr_${uid}`, type: 'i32' })
    locals.push({ name: `__iflet_len_${uid}`, type: 'i32' })
    ctx.locals.set(`__iflet_ptr_${uid}`, [`__iflet_ptr_${uid}`])
    ctx.locals.set(`__iflet_len_${uid}`, [`__iflet_len_${uid}`])
  }

  function visitExpr(expr: AST.Expr) {
    if (expr.kind === 'IfExpr') {
      ifLetLocals(expr)
      visitExpr(expr.condition)
      visitBody(expr.thenBranch)
      for (const elif of expr.elifs) {
        ifLetLocals(elif)
        visitExpr(elif.condition)
        visitBody(elif.thenBranch)
      }
      if (expr.else_) {
        visitBody(expr.else_)
      }
    }
    if (expr.kind === 'CastExpr' || expr.kind === 'AnnotationExpr') {
      visitExpr(expr.expr)
    }
    if (expr.kind === 'MemberExpr') {
      if (expr.member.kind === 'field' && expr.member.name === 'len') {
        locals.push({ name: `__len_${scratchId(expr.span.start)}`, type: 'i32' })
      }
      visitExpr(expr.object)
    }
    if (expr.kind === 'IndexExpr') {
      visitExpr(expr.object)
      visitExpr(expr.index)
    }
    if (expr.kind === 'SliceExpr') {
      for (const x of ['p', 'n', 'a', 'b']) locals.push({ name: `__sl_${x}_${scratchId(expr.span.start)}`, type: 'i32' })
      visitExpr(expr.object)
      if (expr.start) visitExpr(expr.start)
      if (expr.end) visitExpr(expr.end)
    }
    if (expr.kind === 'CoalesceExpr') {
      const uid = scratchId(expr.span.start)
      if (ungroup(expr.expr).kind === 'IndexExpr') {
        locals.push({ name: `__coal_idx_${uid}`, type: 'i32' })
      }
      locals.push({ name: `__coal_ptr_${uid}`, type: 'i32' })
      locals.push({ name: `__coal_len_${uid}`, type: 'i32' })
      if (ungroup(expr.expr).kind === 'IndexExpr') {
        ctx.locals.set(`__coal_idx_${uid}`, [`__coal_idx_${uid}`])
      }
      ctx.locals.set(`__coal_ptr_${uid}`, [`__coal_ptr_${uid}`])
      ctx.locals.set(`__coal_len_${uid}`, [`__coal_len_${uid}`])
      visitExpr(expr.expr)
      visitExpr(expr.fallback)
    }
    if (expr.kind === 'ArrayExpr') {
      let needsSlotLocal = false
      for (const elem of expr.elements) {
        // Any runtime slice element that doesn't split into (ptr, len) parts
        // (a call, a ?? fallback, ...) goes through the scratch local.
        if (isRuntimeExpr(elem, ctx)) needsSlotLocal = true
        visitExpr(elem)
      }
      if (needsSlotLocal) {
        locals.push({ name: '__slot_len', type: 'i32' })
        ctx.locals.set('__slot_len', ['__slot_len'])
      }
    }
    // A repeated value is compiled once per copy, with whatever scratch locals
    // it needs.
    if (expr.kind === 'RepeatExpr') {
      // (a slice that is not its two parts goes through the scratch local,
      // as an array's element does)
      if (isRuntimeExpr(expr.value, ctx)) {
        locals.push({ name: '__slot_len', type: 'i32' })
        ctx.locals.set('__slot_len', ['__slot_len'])
      }
      visitExpr(expr.value)
    }
    if (expr.kind === 'GroupExpr') {
      visitExpr(expr.expr)
    }
    // Parentheses parse as a one-element tuple.
    if (expr.kind === 'TupleExpr') {
      for (const el of expr.elements) {
        if (el.value) visitExpr(el.value)
      }
    }
    if (expr.kind === 'CallExpr') {
      // x.f(a) is compiled as the call f(x, a) the checker recorded for it:
      // its receiver is an argument of that call, and none of this one.
      const lowered = expr.callee.kind === 'MemberExpr' ? checkResult.calls.get(expr) : undefined
      if (lowered) {
        visitExpr(lowered)
        return
      }
      // Integer min, max and abs use an operand twice: one that isn't a plain
      // read is kept in a scratch local.
      const operandType = checkResult.types.get(typeKey(expr.span.start, 'BuiltinCall'))
      if (expr.callee.kind === 'IdentExpr' && ['min', 'max', 'abs'].includes(expr.callee.name) && operandType && isInteger(operandType)) {
        const wasmType = typeToWasm(operandType)[0]
        for (const i of expr.args.keys()) locals.push({ name: builtinScratchLocal(expr.callee.name, i, expr), type: wasmType })
      }
      for (const arg of expr.args) {
        if (arg.value) visitExpr(arg.value)
      }
    }
    if (expr.kind === 'UnaryExpr') {
      // &items[i] with a runtime check keeps the index in a scratch local.
      if (expr.op === '&' && expr.operand.kind === 'IndexExpr') {
        const t = checkResult.exprTypes.get(expr)
        if (t?.kind === 'pointer' && t.optional) {
          locals.push({ name: `__addr_idx_${scratchId(expr.span.start)}`, type: 'i32' })
          locals.push({ name: `__addr_ptr_${scratchId(expr.span.start)}`, type: 'i32' }, { name: `__addr_len_${scratchId(expr.span.start)}`, type: 'i32' })
        }
      }
      visitExpr(expr.operand)
    }
    if (expr.kind === 'BinaryExpr') {
      visitExpr(expr.left)
      visitExpr(expr.right)
    }
  }

  function visitBody(b: AST.FuncBody) {
    if (b.kind === 'Block') {
      for (const s of b.stmts) {
        visitStmt(s)
      }
    } else {
      visitExpr(b.expr)
    }
  }

  visitBody(body)
  for (const name of unclaimed.keys()) claimResult(name)
  return locals
}

// === Module Codegen ===

function labelDataEntries(module: AST.Module, checkResult: TypeCheckResult, dataBuilder: DataSectionBuilder, literalRefs: Map<number, { ptr: number; len: number }>) {
  for (const decl of module.decls) {
    if (decl.kind === 'DataDecl') {
      const sym = checkResult.symbols.get(decl.ident)
      if (!sym || sym.kind === 'generic' || sym.kind === 'typefunc') continue
      // A number written with its type is laid out as itself (0.1:f32,
      // also in parentheses)
      let value = decl.value
      for (;;) {
        const inner = value.kind === 'GroupExpr' ? value.expr
          : value.kind === 'TupleExpr' && value.elements.length === 1 && !value.elements[0].name ? value.elements[0].value : null
        if (!inner) break
        value = inner
      }
      const expr = decl.value.kind === 'AnnotationExpr' ? decl.value.expr : decl.value
      const ref = literalRefs.get(value.span.start) ?? literalRefs.get(expr.span.start)
      if (ref) dataBuilder.addLabel(ref.ptr, `${decl.ident}: ${RT.typeToString(sym.type)}`)
    }
    if (decl.kind === 'DefDecl') {
      const sym = checkResult.symbols.get(decl.ident)
      if (sym?.kind === 'def' && sym.value?.kind === 'data_ptr') {
        const ref = literalRefs.get(sym.value.id)
        if (ref) dataBuilder.addLabel(ref.ptr, `${decl.ident}: ${RT.typeToString(sym.type)}`)
      }
    }
  }
}

// The program's data laid out. More of it than a program can have (2.12) is
// an error at the literal that goes over, in the module of `paths` it is in.
function dataOf(sources: LiteralSource[], options: Parameters<typeof buildMemoryData>[1], paths: string[] = []): ReturnType<typeof buildMemoryData> {
  try {
    return buildMemoryData(sources, options)
  } catch (e) {
    if (!(e instanceof DataLimitError)) throw e
    const error = new BuildError(e.message, e.id % INSTANCE_STRIDE)
    error.path = paths[e.source]
    throw error
  }
}

// checkHost: check that every value from the host is of its type (--check-host)
export function moduleToWat(_module: AST.Module, checkResult: TypeCheckResult, options?: { checkHost?: boolean }): string {
  // (as it was checked: the tables are keyed by the nodes of that)
  const { module } = checkResult
  // What such a module's types are is known only in its program.
  if (checkResult.partial) {
    throw new Error('a module that imports a generic type is compiled as part of its program: compile the program from its entry module')
  }
  // An instance of a generic another module declares is a function of that
  // module, which no module compiled on its own exports.
  if ([...checkResult.symbols.values()].some((sym) => sym.kind === 'generic' && sym.signatureOnly)) {
    throw new Error('a module that imports a generic function is compiled as part of its program: compile the program from its entry module')
  }
  hostEntered = new WeakSet()
  checkHost = !!options?.checkHost
  trustChecked = false
  marks = null
  for (const decl of module.decls) if (decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl') hostEntered.add(decl.item)
  // The inline functions this build puts in somewhere: the others are
  // nothing, and lay out no data (3.5)
  const { spliced, left } = inlineBuild(
    (left) => funcsInOrder(module.decls, checkResult, left.get('')).map((node) => ({ node, checkResult, nameMap: undefined })),
    inlineTargets(checkResult, new Map(), undefined, undefined),
    (spliced) => untestedInstances(new Map([['', checkResult]]), new Set(), spliced),
  )
  const emitted = funcsInOrder(module.decls, checkResult, left.get(''))
  const unspliced = unsplicedIn(checkResult, spliced, left.get(''))
  // Build data section from collected literals
  const { dataBuilder, literalRefs: [literalRefs] } = dataOf([{ literals: checkResult.literals.filter((lit) => !unspliced(lit.id)), types: checkResult.types }], {
    calls: checkResult.calls,
    constants: checkResult.constants,
    fieldOrder: checkResult.fieldOrder,
    variants: checkResult.variants,
    payloads: checkResult.payloads,
    cells: checkResult.cells,
    writable: checkResult.writable,
  })
  labelDataEntries(module, checkResult, dataBuilder, literalRefs)
  const dataSection = dataBuilder.result()

  const ctx = createContext(checkResult, literalRefs, undefined, dataSection.totalSize)
  const globals = new Map<string, string[]>()
  claimGlobals(module, checkResult.symbols, ctx.nameMap, globals)
  programGlobals.set(checkResult.symbols, globals)
  const parts: string[] = ['(module']
  const hostWrappers: string[] = []
  let hasMemory = dataSection.totalSize > 0 || hasMemoryDecl(module) || usesMemory(checkResult, unspliced)

  // Collect imports
  for (const decl of module.decls) {
    if (decl.kind === 'ImportDecl') {
      for (const item of decl.items) {
        parts.push(importItemToWat(decl.module, item, ctx, unnamedImportName(item, checkResult.funcNames, ''), hostWrappers))
      }
    }
  }

  // Add memory if needed: here, or where it goes once the code is known to
  // reach memory (needsMemory)
  const memoryAt = parts.length
  parts.push(...hostWrappers)
  const memoryWat = (): string => memoryDeclWat(getMemoryDecl(module), dataSection.totalSize)
  if (hasMemory) parts.push(memoryWat())

  // Collect function declarations
  inlineBuilds.set(checkResult, inlineTargets(checkResult, literalRefs, undefined, dataSection.totalSize))
  for (const fn of emitted) {
    parts.push(funcToWat(fn, checkResult, literalRefs, undefined, undefined, undefined, dataSection.totalSize))
    parts.push(...nestedToWat(fn, checkResult, literalRefs, undefined, dataSection.totalSize))
  }
  for (const fn of inlineOwners(module.decls, checkResult, spliced)) parts.push(...nestedToWat(fn, checkResult, literalRefs, undefined, dataSection.totalSize))

  // Collect globals
  for (const decl of module.decls) {
    if (decl.kind === 'GlobalDecl') {
      parts.push(globalToWat(decl, ctx))
    }
    if (decl.kind === 'ExportDecl' && decl.item.kind === 'GlobalDecl') {
      parts.push(globalToWat(decl.item, ctx))
    }
  }

  // Collect exports (skip memory exports as they're handled inline above)
  for (const decl of module.decls) {
    if (decl.kind === 'ExportDecl' && decl.item.kind !== 'MemoryDecl' && !isSourceExport(decl)) {
      parts.push(exportToWat(decl, ctx))
    }
  }

  // Data section
  if (dataSection.totalSize > 0) {
    const dataSegments = dataToWat(dataSection)
    for (const seg of dataSegments) {
      parts.push(`  ${seg}`)
    }
  }

  // Emit helper functions if referenced
  parts.push(...wideHelpersFor(parts.join('\n')))
  if (parts.some(p => p.includes('$__mul_hi'))) {
    parts.push(MUL_HI_WAT)
  }

  if (!hasMemory && needsMemory(parts)) parts.splice(memoryAt, 0, memoryWat())
  parts.push(')')
  return tidyRawWat(parts.join('\n'))
}

// The functions of a module in the order they are emitted. A generic's place
// is taken by its instances, in the order of their names: the order instances
// were asked for depends on how the checker walks the program, and a fixed
// order is what lets a generic program and the same program written out by
// hand be the same file. A generic nobody called has no instances, and
// nothing is emitted for it.
// `left`: the instances left out of the build (see untestedInstances).
function funcsInOrder(decls: AST.Declaration[], checkResult: TypeCheckResult, left: ReadonlySet<string> = new Set(), entry = true): AST.FuncDecl[] {
  const instancesOf = new Map<AST.FuncDecl, AST.FuncDecl[]>()
  for (const inst of checkResult.instances) {
    if (left.has(inst.name)) continue
    instancesOf.set(inst.of, [...(instancesOf.get(inst.of) ?? []), inst.decl])
  }
  const funcs: AST.FuncDecl[] = []
  for (const decl of decls) {
    const fn = decl.kind === 'FuncDecl' ? decl : decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl' ? decl.item : null
    if (!fn) continue
    // An inline function is put in at its calls (3.5): one the entry module
    // exports is also a function, for the host.
    if (fn.inline && !(entry && decl.kind === 'ExportDecl' && !isGenericDecl(fn))) continue
    if (!isGenericDecl(fn)) {
      funcs.push(fn)
      continue
    }
    const instances = instancesOf.get(fn) ?? []
    funcs.push(...instances.sort((a, b) => ((a.ident as string) < (b.ident as string) ? -1 : 1)))
  }
  return funcs
}

// The inline functions of a module and the instances of its inline generics
// that are put in somewhere (splicedInline) and emit no function
// (funcsInOrder): the nested functions they declare are emitted all the same.
function inlineOwners(decls: AST.Declaration[], checkResult: TypeCheckResult, spliced: ReadonlySet<AST.FuncDecl>, entry = true): AST.FuncDecl[] {
  const owners: AST.FuncDecl[] = []
  for (const decl of decls) {
    const fn = decl.kind === 'FuncDecl' ? decl : decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl' ? decl.item : null
    if (fn?.inline && !isGenericDecl(fn) && !(entry && decl.kind === 'ExportDecl') && spliced.has(fn)) owners.push(fn)
  }
  for (const inst of checkResult.instances) if (inst.of.inline && spliced.has(inst.decl)) owners.push(inst.decl)
  return owners
}

// The instances of each module (by path) that are left out of the build:
// those that only tests outside it asked for (`tested`: the modules whose
// tests are in it), and the instances only those ask for, however deep. An
// instance given a function a test imports is asked for by that test alone;
// an imported module's tests are checked with the program's and not built
// (12.4, 12.5). `withoutTests`: the build without tests, which has no module
// only tests import, and so none of the instances only those modules' code
// asks for (askedBy.program).
// `spliced`: the inline functions the build puts in somewhere, whose bodies
// ask for instances as the code they are put in does (inlineBuild).
function untestedInstances(checkResults: ReadonlyMap<string, TypeCheckResult>, tested: ReadonlySet<string>, spliced: ReadonlySet<AST.FuncDecl>, withoutTests = false): Map<string, Set<string>> {
  const kept = new Set<InstanceInfo>()
  const queue: InstanceInfo[] = []
  const keep = (inst: InstanceInfo) => {
    if (kept.has(inst)) return
    kept.add(inst)
    queue.push(inst)
  }
  for (const result of checkResults.values()) {
    for (const inst of result.instances) {
      const asked = (withoutTests ? inst.askedBy.program : inst.askedBy.module) || [...inst.askedBy.tests].some((path) => tested.has(path))
      if (asked || [...inst.askedBy.inline].some((fn) => spliced.has(fn))) keep(inst)
    }
  }
  for (let inst = queue.pop(); inst; inst = queue.pop()) for (const next of inst.requests) keep(next)
  return new Map([...checkResults].map(([path, result]) => [path, new Set(result.instances.filter((inst) => !kept.has(inst)).map((inst) => inst.name))]))
}

// What becomes of each literal of a module in a build, by its id: laid out
// with the program's data; laid out after all of it, in a test build, for
// what only the tests built use (a test's own, and an instance's that only
// they ask for), so that the program's data keeps the addresses it has in
// the build without tests (9.0); or not laid out at all, for what the build
// leaves out (the tests of a module whose tests are not built, and the
// instances only those ask for, 12.4, 12.5).
function literalFates(
  module: AST.Module | undefined,
  result: TypeCheckResult,
  left: ReadonlySet<string> | undefined,
  tested: boolean,
  testBuild: boolean,
  // The instances a build without tests leaves out
  withoutTests: ReadonlySet<string>,
): (id: number) => 'program' | 'late' | 'none' {
  if (!testBuild) return () => 'program'
  const tests = (module?.decls ?? []).flatMap((decl) => (decl.kind === 'TestDecl' ? [decl.span] : []))
  return (id) => {
    if (id >= INSTANCE_STRIDE) {
      const inst = result.instances[Math.floor(id / INSTANCE_STRIDE) - 1]
      if (!inst) return 'program'
      if (left?.has(inst.name)) return 'none'
      return withoutTests.has(inst.name) ? 'late' : 'program'
    }
    if (!tests.some((span) => id >= span.start && id < span.end)) return 'program'
    return tested ? 'late' : 'none'
  }
}

// A generic is never exported to the host: there is no one function to
// export, and a generic type is not there at run time at all, nor is a def.
// Its `export` only makes it importable by other source modules.
function isSourceExport(decl: AST.ExportDecl): boolean {
  return decl.item.kind === 'DefDecl' || decl.item.kind === 'TypeFuncDecl' || (decl.item.kind === 'FuncDecl' && isGenericDecl(decl.item))
}

function tidyRawWat(wat: string): string {
  const lines = wat.split('\n')
  const out: string[] = []
  let inFunc = false
  for (const line of lines) {
    const trimmed = line.trim()
    if (trimmed === '') continue
    if (trimmed.startsWith('(func ')) { inFunc = true; out.push('  ' + trimmed); continue }
    if (inFunc && trimmed === ')') { out.push('  )'); inFunc = false; continue }
    if (trimmed.startsWith('(module') || trimmed === ')') { out.push(trimmed); continue }
    out.push((inFunc ? '    ' : '  ') + trimmed)
  }
  return out.join('\n') + '\n'
}

// `skip`: where nothing is emitted (unsplicedIn)
function usesMemory(checkResult: TypeCheckResult, skip?: (offset: number) => boolean): boolean {
  for (const [key, type] of checkResult.types) {
    if (skip?.(Number.parseInt(key, 10))) continue
    // The operand of a sizeof is a type the program names, not a value it has.
    if (key.endsWith(':SizeofType')) continue
    // The type of a name where a for, an if let or a pattern's named part
    // binds it is there for the editor: the value it is bound to is
    // recorded where it is.
    if (key.endsWith(':Binding')) continue
    const u = unwrap(type)
    if (u.kind === 'pointer' || u.kind === 'slice') return true
  }
  return false
}

// Whether the code emitted reads or writes memory. usesMemory answers from
// the types the checker recorded, before any code is emitted, and misses a
// pointer it has no entry for (one bound by a pattern, one cast from an
// integer): the code is the answer for those.
const MEMORY_OP = /(?<![\w$.])(?:(?:i32|i64|f32|f64|v128)\.(?:atomic\.)?(?:load|store)|memory\.(?:size|grow|copy|fill|init))/
function needsMemory(parts: string[]): boolean {
  return parts.some(p => MEMORY_OP.test(p))
}

// The memory a module declares, or that its program is given: at least the
// pages its data takes.
function memoryDeclWat(memDecl: { exportName: string | null; min: number | null; at: number } | null, dataSize: number, path?: string): string {
  const implicitMin = Math.max(1, Math.ceil(dataSize / 65536))
  const min = memDecl ? (memDecl.min ?? implicitMin) : implicitMin
  // The data is laid out in the memory when the module starts (7.3).
  if (memDecl && min < Math.ceil(dataSize / 65536)) {
    const error = new BuildError(`memory minimum ${min} is too small for the data: it ends at ${dataSize} bytes, which needs ${Math.ceil(dataSize / 65536)} pages`, memDecl.at)
    error.path = path
    throw error
  }
  // (the empty name is a name: export "" memory 1)
  return memDecl && memDecl.exportName !== null
    ? `  (memory (export ${watString(memDecl.exportName)}) ${min})`
    : `  (memory ${min})`
}

// The names of the tests of a test build (testBuildNames).
type TestBuildNames = {
  // __test<n> for the nth test of the build, a group too
  ids: Map<AST.TestDecl, string>
  // the checker's (testsToRun), for each test that is run
  exports: Map<AST.TestDecl, string>
  // the WAT name of what each import a test declares imports: of a global,
  // the name its wasm globals are known by (programGlobals)
  imports: Map<AST.ImportItem, string>
}

// The tests of the build, numbered in the order of each file's source, a
// group before the tests it holds, as the checker numbers them (testIds):
// the function of test n is $__test<n> in the WAT, and in a module other
// than the entry the module's prefix comes first, as on its other names
// (`prefix`). What a test declares is named under it: a function
// $__test<n>.<name>, a nested function of the test $__test<n>.<name> too,
// a function it imports from the host $__test<n>.<name> and a host global's
// wasm globals so too, named apart as a module's are (claimGlobalNames). So
// no two tests' names meet, whatever the tests are called and whatever they
// declare, and none meets a name of the program's: the entry module's begin
// with a letter, another module's with its tag and $, and the compiler's
// helpers are not __test and a digit. A function or global a test imports
// from another module is that module's, in the WAT once whatever names the
// tests give it.
function testBuildNames(
  tested: Iterable<string>,
  modules: Map<string, LoadedModule>,
  checkResults: Map<string, TypeCheckResult>,
  sourceImportNames: (decl: AST.ImportDecl, path: string) => Map<AST.ImportItem, string>,
  globals: Map<string, string[]>,
  prefix: (path: string) => string,
): TestBuildNames {
  const names: TestBuildNames = { ids: new Map(), exports: new Map(), imports: new Map() }
  const visit = (path: string, test: AST.TestDecl, ids: Map<AST.TestDecl, string>): void => {
    const own = ids.get(test) as string
    const id = prefix(path) ? `${prefix(path)}$${own}` : own
    names.ids.set(test, id)
    const claimed = new Set<string>()
    for (const item of test.children) {
      if (item.kind === 'TestDecl') visit(path, item, ids)
      if (item.kind !== 'ImportDecl') continue
      if (isSourceImport(item.module)) {
        for (const [imported, wat] of sourceImportNames(item, path)) names.imports.set(imported, wat)
        continue
      }
      for (const imported of item.items) {
        if (imported.item.kind === 'ImportFunc') names.imports.set(imported, `${id}.${imported.item.ident ?? unnamedImportWat(imported.name)}`)
        if (imported.item.kind === 'ImportGlobal') {
          const ident = imported.item.ident
          const symbols = checkResults.get(path)?.symbols
          const sym = symbols && importedGlobal(imported.item, symbols)
          const type = sym?.kind === 'global' ? sym.type : resolveAstType(imported.item.type as AST.Type)
          globals.set(`${id}.${ident}`, claimGlobalNames(ident, type, claimed).map((w) => `${id}.${w}`))
          names.imports.set(imported, `${id}.${ident}`)
        }
      }
    }
  }
  for (const path of tested) {
    const decls = modules.get(path)?.module.decls ?? []
    const ids = testIds(decls)
    for (const decl of decls) if (decl.kind === 'TestDecl') visit(path, decl, ids)
  }
  for (const { decl, exportName } of testsOfBuild(tested, modules)) names.exports.set(decl, exportName)
  return names
}

// The tests a build runs, of the files it tests in turn, each with the name
// it is exported under. Two files' tests of one name are told apart by the
// later's file: test:lib_ents:t.
function testsOfBuild(tested: Iterable<string>, modules: Map<string, LoadedModule>): { decl: AST.TestDecl; exportName: string; title: string }[] {
  const taken = new Set<string>()
  const tests: { decl: AST.TestDecl; exportName: string; title: string }[] = []
  for (const path of tested) {
    for (const test of testsToRun(modules.get(path)?.module.decls ?? [])) {
      let exportName = test.exportName
      if (taken.has(exportName)) {
        const qualified = `test:${basename(path).replace(/[^A-Za-z0-9_]/g, '_')}:${exportName.slice('test:'.length)}`
        exportName = qualified
        for (let n = 2; taken.has(exportName); n++) exportName = `${qualified}_${n}`
      }
      taken.add(exportName)
      tests.push({ ...test, exportName })
    }
  }
  return tests
}

// The name a test knows what an import imports by
function importedAs(item: AST.ImportItem): string | undefined {
  if (item.item.kind === 'ImportFunc') return item.item.ident ?? item.name
  if (item.item.kind === 'ImportGlobal') return item.item.ident
  return undefined
}

// A test's function and what it declares, named as testBuildNames says. A
// def, a data block or a global the test declares is found where it is used
// by where the checker found it declared (namedSymbol); its functions are
// nested functions of its function (nestedToWat); its imports are its names
// while it and the tests it holds are emitted.
// What a test's import names in the WAT, by the name the test calls each by
function testImportNames(decl: AST.ImportDecl, names: TestBuildNames): [string, string][] {
  return decl.items.flatMap((imported): [string, string][] => {
    const local = importedAs(imported)
    const wat = names.imports.get(imported)
    // One that cannot be called is left out: its name can be a key of
    // another declaration, a nested function's path (unnamedImportWat).
    if (imported.item.kind === 'ImportFunc' && !imported.item.ident && unnamedImportWat(imported.name) !== imported.name) return []
    return local === undefined || wat === undefined ? [] : [[local, wat]]
  })
}

function emitTestDecl(
  decl: AST.TestDecl,
  ctx: CodegenContext,
  checkResult: TypeCheckResult,
  literalRefs: Map<number, { ptr: number; len: number }>,
  names: TestBuildNames,
  parts: string[],
): void {
  const watId = names.ids.get(decl) as string

  const shadowed = new Map<string, string | undefined>()
  const stmts: AST.Statement[] = []
  let hasNestedTests = false

  for (const item of decl.children) {
    if (item.kind === 'TestDecl') {
      hasNestedTests = true
    } else if (item.kind === 'ImportDecl') {
      // Emitted with the module's imports; here the test's name for each
      // is its name in the WAT
      for (const [local, wat] of testImportNames(item, names)) {
        if (!shadowed.has(local)) shadowed.set(local, ctx.nameMap.get(local))
        ctx.nameMap.set(local, wat)
      }
    } else if (item.kind !== 'FuncDecl' && item.kind !== 'TypeFuncDecl' && item.kind !== 'DefDecl' && item.kind !== 'DataDecl') {
      stmts.push(item)
    }
  }

  if (hasNestedTests) {
    // Group: recurse into nested tests
    for (const item of decl.children) {
      if (item.kind === 'TestDecl') {
        emitTestDecl(item, ctx, checkResult, literalRefs, names, parts)
      }
    }
  } else if (decl.name) {
    // Leaf test: emit as a function, which the test runner calls, also one
    // that holds only declarations (testsToRun lists every named leaf test)
    ctx.testMode = true
    // Its locals are its own, named as a function's are (claimLocals).
    ctx.locals = new Map()
    ctx.claimed = new Map()
    ctx.bindings = new Map()
    // Collect locals first: codegen looks up how multi-value locals flatten.
    const rawLocals = collectTestLocals(stmts, ctx, checkResult)
    const testBody: AST.Block = { kind: 'Block', stmts, span: decl.span }
    const write = (shallow: boolean) => {
      ctx.scratch = []
      ctx.localNames = new Set(rawLocals.map((l) => l.name))
      ctx.shallow = shallow
      return bodyToWat(testBody, ctx)
    }
    // As funcToWat does: code nested too deep is written again to nest less.
    let body = unsplice(write(false))
    if (controlDepth(body) > MAX_NESTED_DEPTH || nestingOf(body) > MAX_NESTING) body = unsplice(write(true))
    ctx.shallow = false
    checkNesting(body, `test ${JSON.stringify(decl.name)}`, decl.span.start)
    ctx.testMode = false
    const seen = new Set<string>()
    const locals = placeSpliced(rawLocals, ctx.scratch ?? []).filter(l => {
      if (seen.has(l.name)) return false
      seen.add(l.name)
      return true
    })
    const localStr = declareUsedLocals(locals, body, ' ')
    // The name as a string literal would be written: a comment ends at a line end.
    const testLabel = ` ;; test ${JSON.stringify(decl.name)}`
    parts.push(`(func $${watId} ${localStr}${testLabel}\n  ${body}\n)`)
    parts.push(`  (export "${names.exports.get(decl)}" (func $${watId}))`)
  }
  // The nested functions of the test's statements, after its function. A
  // group's and an anonymous test's are emitted too, though their statements
  // never run: an instance may have been given one (N36, N37).
  parts.push(...nestedToWat(decl, checkResult, literalRefs, ctx.nameMap, ctx.dataSectionSize, ctx.symbols))
  for (const [name, wat] of shadowed) {
    if (wat !== undefined) ctx.nameMap.set(name, wat)
    else ctx.nameMap.delete(name)
  }
}

function collectTestLocals(
  stmts: AST.Statement[],
  ctx: CodegenContext,
  checkResult: TypeCheckResult,
): LocalDecl[] {
  const fakeBody: AST.Block = { kind: 'Block', stmts, span: { start: 0, end: 0 } }
  return collectLocals(fakeBody, ctx, checkResult)
}

function hasMemoryDecl(module: AST.Module): boolean {
  for (const decl of module.decls) {
    if (decl.kind === 'MemoryDecl') return true
    if (decl.kind === 'ExportDecl' && decl.item.kind === 'MemoryDecl') return true
  }
  return false
}

function getMemoryDecl(module: AST.Module): { exportName: string | null; min: number | null; at: number } | null {
  for (const decl of module.decls) {
    if (decl.kind === 'MemoryDecl') {
      return { exportName: null, min: decl.min, at: decl.span.start }
    }
    if (decl.kind === 'ExportDecl' && decl.item.kind === 'MemoryDecl') {
      return { exportName: decl.name, min: decl.item.min, at: decl.span.start }
    }
  }
  return null
}

// `watName`: the name in the WAT, where it is not the name the module knows
// the import by (an import a test declares).
// hosts: the host imports with ranges in them, where they are wanted (HostItem)
function importItemToWat(moduleName: string, item: AST.ImportItem, ctx: CodegenContext, watName?: string, wrappers?: string[], hosts?: HostItem[]): string {
  const imp = item.item

  // (one of the host has its declaration written)
  if (imp.kind === 'ImportFunc' && imp.signature) {
    const name = ctx.funcNames.get(imp) ?? imp.ident ?? item.name
    // Get function type from signature
    const params: string[] = []
    const results: string[] = []
    // The types are the checker's, part by part: a type that is a name (a
    // `type`, an applied generic type) is known only there, and read off the
    // syntax it would be no value at all. The import's own: by name, it can
    // be a test's function or import of the name (#74).
    const sym = ctx.funcSyms?.get(imp) ?? ctx.symbols.get(name)
    const checked = (from: 'params' | 'returns', index: number, count: number, ast: AST.Type): ResolvedType => {
      const fields = sym?.kind === 'func' ? sym.type[from] : []
      return fields.length === count ? fields[index].type : resolveAstType(ast)
    }

    // Parse input type for params
    const own: Pick<CodegenContext, 'claimed'> = {}
    if (imp.signature.input.kind === 'CompositeType') {
      const fields = imp.signature.input.fields
      for (const [index, field] of fields.entries()) {
        const resolved = checked('params', index, fields.length, field.type)
        const flattened = flattenType(resolved)
        if (field.ident) {
          // Named as a function's params are, so that no two are named alike.
          const names = claimLocals(own, field.ident, resolved, null, true)
          for (const [i, f] of flattened.entries()) params.push(`(param $${names[i]} ${f.wasmType})`)
        } else {
          for (const f of flattened) {
            params.push(`(param ${f.wasmType})`)
          }
        }
      }
    }

    // A signature whose input is a type's name (`func take Arg -> u32`)
    // takes that struct's fields, as the checker made them its parameters
    if (imp.signature.input.kind !== 'CompositeType' && sym?.kind === 'func') {
      for (const param of sym.type.params) {
        for (const f of flattenType(param.type)) params.push(`(param ${f.wasmType})`)
      }
    }

    // Parse output type for results
    if (imp.signature.output.kind === 'CompositeType') {
      const fields = imp.signature.output.fields
      for (const [index, field] of fields.entries()) {
        const wasmTypes = typeToWasm(checked('returns', index, fields.length, field.type))
        for (const wt of wasmTypes) {
          results.push(wt)
        }
      }
    } else {
      const wasmTypes = typeToWasm(checked('returns', 0, 1, imp.signature.output))
      for (const wt of wasmTypes) {
        results.push(wt)
      }
    }

    const paramsStr = params.join(' ')
    const resultsStr = results.length > 0 ? `(result ${results.join(' ')})` : ''

    const funcName = watName ?? ctx.nameMap.get(name) ?? name
    const wrapper = wrappers && !isSourceImport(moduleName) && sym?.kind === 'func' ? hostWrapper(funcName, sym.type.params.map((p) => p.type), sym.type.returns.map((r) => r.type)) : null
    if (wrapper) wrappers?.push(marked(wrapper.wat, item))
    const ranges = !isSourceImport(moduleName) && sym?.kind === 'func' ? funcRanges('import', sym.type) : []
    if (sym?.kind === 'func' && ranges.length > 0) hosts?.push({ dir: 'import', module: moduleName, name: item.name, kind: 'func', ...wasmSignature(sym.type), globals: [], ranges })
    return `  (import ${watString(moduleName)} ${watString(item.name)} (func $${wrapper?.inner ?? funcName} ${paramsStr} ${resultsStr}))${rangesNote(ranges)}`
  }

  if (imp.kind === 'ImportGlobal' && imp.type) {
    // As exported: one wasm global per value, named with its part's suffix.
    const sym = importedGlobal(imp, ctx.symbols)
    const type = sym?.kind === 'global' ? sym.type : resolveAstType(imp.type)
    const wasmTypes = typeToWasm(type)
    const names = globalNames(imp.ident, type, ctx, watName)
    const suffixes = flatSuffixes(type)
    const ranges = itemRanges([{ name: null, type }], 'globals', 'host', () => item.name)
    if (ranges.length > 0) hosts?.push({ dir: 'import', module: moduleName, name: item.name, kind: 'global', params: [], results: [], globals: suffixes.map((suffix) => `${item.name}${suffix}`), ranges })
    const notes = globalNotes(ranges, suffixes.length)
    return suffixes
      .map((suffix, i) => `  (import ${watString(moduleName)} ${watString(`${item.name}${suffix}`)} (global $${names[i]} ${wasmTypes[i]}))${notes[i]}`)
      .join('\n')
  }

  return ''
}

// A global is one wasm global per wasm value of its type: a slice, struct or
// wide integer global is several, each with its part of the initializer.
function globalToWat(decl: AST.GlobalDecl, ctx: CodegenContext): string {
  const name = patternIdent(decl.pattern)
  const type = ctx.types.get(typeKey(decl.pattern.span.start, decl.pattern.kind))
  if (!type) {
    throw new Error(`Missing type for global '${name}' at offset ${decl.span.start}`)
  }
  const wasmTypes = typeToWasm(type)
  if (!decl.value) {
    return globalNames(name, type, ctx).map((n, i) => `  (global $${n} (mut ${wasmTypes[i]}) ${zeroOf(wasmTypes[i])})`).join('\n')
  }
  // The initializer is one constant instruction for each wasm value: exprToWat
  // emits the checker's value for each constant in it.
  // none, cast or annotated as any optional, is the global's own none
  let bare: AST.Expr = decl.value
  while (bare.kind === 'CastExpr' || bare.kind === 'AnnotationExpr' || bare.kind === 'GroupExpr') bare = bare.expr
  const init = isNoneLiteral(bare) ? noneOf(type) : exprToWat(decl.value, ctx)
  const inits = trySplitMultiValue(init, wasmTypes.length)
  if (!inits) throw new Error(`global '${name}' needs a constant for each of its ${wasmTypes.length} values`)

  return globalNames(name, type, ctx).map((n, i) => `  (global $${n} (mut ${wasmTypes[i]}) ${inits[i]})`).join('\n')
}

// A constant's value as an instruction of a type held in one wasm value, or
// as the i64 parts of a wide integer, least significant first.
function constantToWat(value: StoredValue, type: ResolvedType, ctx: CodegenContext): string | null {
  if (isAddress(value)) {
    const known = settled(value, (id) => {
      const ref = ctx.literalRefs.get(id)
      if (!ref) throw new Error(`Missing the data of literal ${id}`)
      return ref.ptr
    })
    if (unwrap(type).kind === 'slice') {
      // (the name of data is the slice, which codegen makes of its place)
      if (value.kind === 'data_ptr') return null
      if (value.len === undefined || known.kind !== 'int') throw new Error('A slice of static storage has no known length')
      return `(i32.const ${known.value}) (i32.const ${value.len})`
    }
    value = known
  }
  const wide = wideIntParts(type)
  if (wide > 0 && value.kind === 'int') {
    return Array.from({ length: wide }, (_, i) => `(i64.const ${BigInt.asIntN(64, value.value >> BigInt(i * 64))})`).join(' ')
  }
  if (typeToWasm(type).length !== 1) return null
  const wt = typeToWasmSingle(type)
  if (value.kind === 'bool') return `(i32.const ${value.value ? 1 : 0})`
  if (value.kind === 'type' || value.kind === 'func') return null
  if (wt === 'f32' || wt === 'f64') {
    if (value.kind !== 'float') return null
    return `(${wt}.const ${floatConstText(wt, value)})`
  }
  if (value.kind === 'float') return null
  // A complement or a sub-word value: the bits it has in this type.
  const bits = (primitiveByteSize(type) ?? 4) * 8
  return `(${wt}.const ${isSigned(type) ? BigInt.asIntN(bits, value.value) : BigInt.asUintN(bits, value.value)})`
}

// A range in what crosses between the program and the host (reference
// 7.2): a ranged integer in a function's parameter or result, in a global,
// or in the memory a pointer there points to.
export interface HostRange {
  // Where it is, as the source names it: `i`, `p.x` (a field), `v[*]` (each
  // element of a `[N]T`, or of what a slice or many-pointer points to), `p.*`
  // (what a pointer points to), `s.Circle.r` (a field of a variant's payload),
  // and `result`, `result.1` or `result.n` for a result.
  path: string
  // Its type, `u32#6`, which holds 0 to max - 1
  type: string
  max: bigint
  // Who keeps the value in its range: the side that gives the register, the
  // host for an export's parameters, an import's results and an imported
  // global, the program for an export's results and an import's
  // parameters; both for an exported global and for anything in memory,
  // which either side may write. The program checks no promise.
  keeper: 'host' | 'program' | 'both'
  // The wasm values it crosses in, by their index among the function's
  // parameters or results, or the global's wasm globals: one for each element
  // of a `[N]T`, and for one in memory the pointer that points to it.
  in: 'params' | 'results' | 'globals'
  at: number[]
  // In the memory the pointer at `at` points to
  memory?: true
}

// An export or a host import with ranges in it, by the name the host knows
// it by (not the WAT's escaped one), with its wasm parameter and result types
// (a function's), or its wasm globals' names (a global's: `g_x`, `g_y`)
export interface HostItem {
  dir: 'export' | 'import'
  module?: string
  name: string
  kind: 'func' | 'global'
  params: string[]
  results: string[]
  globals: string[]
  ranges: HostRange[]
  // The brand of each wasm value of params and results, where one is a
  // number of a brand (reference 2.13): the host sees it under its name
  brands?: { params: (HostBrand | null)[]; results: (HostBrand | null)[] }
}

// A brand the host sees: its name in the module that declares it, and that
// module's file, which tells brands of one name apart
export interface HostBrand {
  name: string
  home: string
}

// The brand each wasm value of these fields is, where a field is a number of
// a declared brand; null for any other. (A generic type's application has no
// name of its own.)
function brandNames(fields: readonly RT.ResolvedField[]): (HostBrand | null)[] {
  return fields.flatMap((f) => {
    const values = flattenType(f.type)
    const brand = RT.opaqueBrand(f.type)
    const home = brand?.home
    const own = brand && home !== undefined && !RT.claimedIndex(f.type) && values.length === 1 && RT.unwrap(RT.brandBase(f.type)).kind === 'primitive'
    return values.map(() => (own ? { name: brand.key.slice(home.length + 1), home } : null))
  })
}

// The ranges in a value of `type` that crosses at wasm value `first` (or,
// lying in memory, at the pointer `memory`), into `out`
function rangesIn(type: ResolvedType, path: string, first: number, memory: number | null, out: Omit<HostRange, 'keeper' | 'in'>[], seen: Set<ResolvedType>): void {
  const t = unwrap(type)
  // How many wasm values a part takes, where they are counted: in memory
  // everything is at its pointer, and a type there may be too large to
  // count out (an array of 2^30 elements)
  const width = (part: ResolvedType) => (memory === null ? flattenType(part).length : 0)
  if (t.kind === 'primitive') {
    if (t.max !== undefined) out.push({ path, type: RT.typeToString(t), max: t.max, at: [memory ?? first], ...(memory !== null && { memory: true as const }) })
  } else if (t.kind === 'tuple') {
    let i = first
    for (const [k, f] of t.fields.entries()) {
      rangesIn(f.type, `${path}.${f.name ?? k}`, i, memory, out, seen)
      i += width(f.type)
    }
  } else if (t.kind === 'enum') {
    // Its tag, then the slots its payloads share (enumSlots)
    for (const v of t.variants) {
      let i = first + 1
      for (const [k, f] of (v.fields ?? []).entries()) {
        rangesIn(f.type, `${path}.${v.name}.${f.name ?? k}`, i, memory, out, seen)
        i += width(f.type)
      }
    }
  } else if (t.kind === 'array' && RT.isValueArray(t)) {
    // Each element: the same ranges, at each element's values
    const elements: typeof out = []
    rangesIn(t.element, `${path}[*]`, first, memory, elements, seen)
    if (memory !== null || elements.length === 0) {
      out.push(...elements)
      return
    }
    const count = t.sizes?.[0] as number
    const per = width(t.element)
    const total = width(t)
    for (const r of elements) {
      out.push({ ...r, at: total === count * per ? Array.from({ length: count }, (_, k) => r.at.map((a) => a + k * per)).flat() : Array.from({ length: total }, (_, k) => first + k) })
    }
  } else if (t.kind === 'pointer' || t.kind === 'slice' || t.kind === 'array') {
    // What it points to, in memory, reached through it. A many-pointer,
    // [*]T, points to elements. A type with parts is walked once in an item,
    // its ranges listed under the first path that reaches it: types that
    // point to each other would otherwise list every path through them.
    const to = t.kind === 'pointer' ? unwrap(t.pointee) : null
    const many = to?.kind === 'array' && to.sizes === null ? to : null
    const pointee = t.kind === 'pointer' ? (many ? many.element : t.pointee) : t.element
    if (unwrap(pointee).kind !== 'primitive') {
      if ([...seen].some((s) => RT.typeEquals(s, pointee))) return
      seen.add(pointee)
    }
    rangesIn(pointee, t.kind === 'pointer' && !many ? `${path}.*` : `${path}[*]`, first, memory ?? first, out, seen)
  }
}

// The ranges in a function's parameters or results, or a global's value,
// each with who keeps it (HostRange): `keeper`, the side that gives the
// registers, or both for what lies in memory. `seen`: the types with parts
// the item's pointers reached so far (rangesIn).
function itemRanges(fields: readonly RT.ResolvedField[], into: 'params' | 'results' | 'globals', keeper: HostRange['keeper'], name: (field: RT.ResolvedField, k: number) => string, seen = new Set<ResolvedType>()): HostRange[] {
  const found: Omit<HostRange, 'keeper' | 'in'>[] = []
  let i = 0
  for (const [k, f] of fields.entries()) {
    rangesIn(f.type, name(f, k), i, null, found, seen)
    i += flattenType(f.type).length
  }
  return found.map((r) => ({ ...r, keeper: r.memory ? 'both' : keeper, in: into }))
}

// A function's ranges as the host sees them from the side it is on
function funcRanges(dir: HostItem['dir'], type: RT.FuncRT): HostRange[] {
  const results = type.returns
  const seen = new Set<ResolvedType>()
  return [
    ...itemRanges(type.params, 'params', dir === 'export' ? 'host' : 'program', (p, k) => p.name ?? `${k}`, seen),
    ...itemRanges(results, 'results', dir === 'export' ? 'program' : 'host', (r, k) => (results.length === 1 && !r.name ? 'result' : `result.${r.name ?? k}`), seen),
  ]
}

const KEEPERS: Record<HostRange['keeper'], string> = { host: 'the host keeps', program: 'the program keeps', both: 'the host and the program keep' }

// A function's wasm parameter and result types
function wasmSignature(type: RT.FuncRT): { params: string[]; results: string[] } {
  const wasm = (fields: readonly RT.ResolvedField[]) => fields.flatMap((f) => flattenType(f.type).map((v) => v.wasmType))
  return { params: wasm(type.params), results: wasm(type.returns) }
}

// The ranges as the WAT shows them beside an export or an import:
// ` ;; the host keeps i: u32#6 (0..5); the program keeps result: u8#4
// (0..3)`, or '' for none
export function rangesNote(ranges: readonly HostRange[]): string {
  const groups = (['host', 'program', 'both'] as const)
    .map((keeper) => ranges.filter((r) => r.keeper === keeper))
    .filter((group) => group.length > 0)
    .map((group) => `${KEEPERS[group[0].keeper]} ${group.map((r) => `${r.path}: ${r.type} (0..${r.max - 1n})`).join(', ')}`)
  return groups.length > 0 ? ` ;; ${groups.join('; ')}` : ''
}

// Each wasm global of a global, with the note of the ranges it holds
function globalNotes(ranges: readonly HostRange[], count: number): string[] {
  return Array.from({ length: count }, (_, i) => rangesNote(ranges.filter((r) => r.at.includes(i))))
}

// hosts: the exports with ranges in them, where they are wanted (HostItem)
function exportToWat(decl: AST.ExportDecl, ctx: CodegenContext, hosts?: HostItem[]): string {
  const name = decl.name
  const item = decl.item

  if (item.kind === 'FuncDecl') {
    const funcName = ctx.funcNames.get(item) ?? item.ident ?? 'anonymous'
    const watName = ctx.nameMap.get(funcName) ?? funcName
    // Through the function that checks what the host passes, where there is one
    const sym = ctx.funcSyms?.get(item) ?? ctx.symbols.get(funcName)
    const checked = sym?.kind === 'func' && entryWrapper(watName, sym.type.params.map((p) => p.type), []) !== null
    const ranges = sym?.kind === 'func' ? funcRanges('export', sym.type) : []
    const brands = sym?.kind === 'func' ? { params: brandNames(sym.type.params), results: brandNames(sym.type.returns) } : null
    const branded = !!brands && [...brands.params, ...brands.results].some((b) => b !== null)
    if (sym?.kind === 'func' && (ranges.length > 0 || branded)) hosts?.push({ dir: 'export', name, kind: 'func', ...wasmSignature(sym.type), globals: [], ranges, ...(branded && { brands: brands ?? undefined }) })
    return `  (export ${watString(name)} (func $${watName}${checked ? '%entry' : ''}))${rangesNote(ranges)}`
  }

  if (item.kind === 'GlobalDecl') {
    // Each wasm global of a multi-value global is exported under the name
    // with its part's suffix: order_ptr, order_len.
    const globalName = patternIdent(item.pattern)
    const type = ctx.types.get(typeKey(item.pattern.span.start, item.pattern.kind))
    const suffixes = type ? flatSuffixes(type) : ['']
    const watName = ctx.nameMap.get(globalName) ?? globalName
    const names = type ? globalNames(globalName, type, ctx) : [watName]
    // A mutable global: the host may write it too
    const ranges = type ? itemRanges([{ name: null, type }], 'globals', 'both', () => name) : []
    if (ranges.length > 0) hosts?.push({ dir: 'export', name, kind: 'global', params: [], results: [], globals: suffixes.map((suffix) => `${name}${suffix}`), ranges })
    const notes = globalNotes(ranges, suffixes.length)
    return suffixes.map((suffix, i) => `  (export ${watString(`${name}${suffix}`)} (global $${names[i]}))${notes[i]}`).join('\n')
  }

  if (item.kind === 'MemoryDecl') {
    return `  (export ${watString(name)} (memory 0))`
  }

  return ''
}

function patternIdent(pattern: AST.Pattern): string {
  if (pattern.kind === 'IdentPattern') return pattern.name
  throw new Error('global destructuring is not supported yet')
}

// Helper to convert AST type to resolved type (simplified)
function resolveAstType(type: AST.Type): ResolvedType {
  switch (type.kind) {
    case 'PrimitiveType':
      return { kind: 'primitive', name: type.name }
    case 'PointerType':
      return { kind: 'pointer', pointee: resolveAstType(type.pointee) }
    case 'IndexedType': {
      // Every type codegen needs comes from the checker by now; a length
      // that is an expression is only known there.
      if (type.size === 'expr') throw new Error('an array length written as an expression is resolved by the checker')
      const element = resolveAstType(type.element)
      // Slice: []T (size is null, not many-pointer)
      if (type.size === null && !type.manyPointer) {
        return { kind: 'slice', element }
      }
      // Array: [N]T, or [*]T with no sizes
      return { kind: 'array', element, sizes: typeof type.size === 'number' ? [type.size] : null }
    }
    case 'CompositeType':
      // (u32) is u32
      if (ungroupedType(type) !== type) return resolveAstType(ungroupedType(type))
      return {
        kind: 'tuple',
        fields: type.fields.map((f) => ({
          name: f.ident,
          type: resolveAstType(f.type),
        })),
      }
    case 'FuncType':
      return {
        kind: 'func',
        params: typeToFields(resolveAstType(type.input)),
        returns: typeToFields(resolveAstType(type.output)),
      }
    default:
      return { kind: 'void' }
  }
}

const MUL_HI_WAT = `(func $__mul_hi (param $a i64) (param $b i64) (result i64)
  (local $al i64) (local $ah i64) (local $bl i64) (local $bh i64) (local $t i64) (local $u i64)
  (local.set $al (i64.and (local.get $a) (i64.const 4294967295)))
  (local.set $ah (i64.shr_u (local.get $a) (i64.const 32)))
  (local.set $bl (i64.and (local.get $b) (i64.const 4294967295)))
  (local.set $bh (i64.shr_u (local.get $b) (i64.const 32)))
  (local.set $t (i64.shr_u (i64.mul (local.get $al) (local.get $bl)) (i64.const 32)))
  (local.set $t (i64.add (local.get $t) (i64.mul (local.get $ah) (local.get $bl))))
  (local.set $u (i64.add (i64.and (local.get $t) (i64.const 4294967295)) (i64.mul (local.get $al) (local.get $bh))))
  (i64.add (i64.add (i64.shr_u (local.get $t) (i64.const 32)) (i64.shr_u (local.get $u) (i64.const 32))) (i64.mul (local.get $ah) (local.get $bh)))
)`

function typeToFields(t: ResolvedType): ResolvedField[] {
  if (t.kind === 'void') return []
  if (t.kind === 'tuple') return t.fields
  return [{ name: null, type: t }]
}

// === Multi-module Codegen ===

import { basename } from 'path'

function modulePrefix(filePath: string): string {
  return basename(filePath, '.ents').replace(/[^a-zA-Z0-9_]/g, '_')
}

// A name an import or an export gives, as a WAT string: printable ASCII as it
// is, and a quote, a backslash and each byte of anything else as \hh, so
// that any text the source spells is the name in the module (7.1, 7.2)
function watString(text: string): string {
  let out = ''
  for (const byte of new TextEncoder().encode(text)) {
    out += byte >= 0x20 && byte < 0x7f && byte !== 0x22 && byte !== 0x5c ? String.fromCharCode(byte) : `\\${byte.toString(16).padStart(2, '0')}`
  }
  return `"${out}"`
}

// The WAT name of a function import without a local name, given the name the
// checker knows it by. Where that is an identifier the import is called by
// it, and it is the import's WAT name too. Any other name cannot be called
// (7.1) and can be any text: a nested function's path (console.log), the
// name of a test's function (__test1), a space (two words). Such an import
// is named with a % first, which no other WAT name has, and with each
// character a WAT name does not hold, and each %, written as %XX.
function unnamedImportWat(known: string): string {
  if (isCallableName(known)) return known
  const bytes = (c: string) => [...new TextEncoder().encode(c)].map((b) => `%${b.toString(16).toUpperCase().padStart(2, '0')}`).join('')
  return `%${known.replace(/[^A-Za-z0-9!#&'*+\-./:<=>?@^_`|~]/gu, bytes)}`
}

// The WAT name of a module's host import of a function, where it has no
// local name that is an identifier (see unnamedImportWat), with the module's
// prefix. It is given to importItemToWat as it is: the name the checker knows
// the import by can be another declaration's key in the module's name map (a
// nested function's path, console.log).
function unnamedImportName(item: AST.ImportItem, funcNames: ReadonlyMap<AST.FuncDecl | AST.ImportFunc, string> | undefined, prefix: string): string | undefined {
  // One whose name can be called is called by the name the checker knows it
  // by, as its calls are
  if (item.item.kind !== 'ImportFunc' || item.item.ident || isCallableName(item.name)) return undefined
  // The checker knows one that cannot be called with a % first (callableName)
  const name = funcNames?.get(item.item) ?? item.name
  const known = name.startsWith('%') ? name.slice(1) : name
  const wat = unnamedImportWat(known)
  if (wat === known) return undefined
  return prefix ? `${prefix}$${wat}` : wat
}

export function programToWat(...build: Parameters<typeof buildProgram>): string {
  try {
    return buildProgram(...build)
  } finally {
    trustChecked = false
  }
}

function buildProgram(
  loadedModules: Map<string, LoadedModule>,
  checkedModules: Map<string, TypeCheckResult>,
  entryPath: string,
  // hosts: filled with the exports and host imports that have ranges in
  // them, for what describes the interface (encantis lib); checkHost: check
  // that every value from the host is of its type (--check-host); marks:
  // filled with the places in the source the WAT's marks stand for, for a
  // text only marks.ts reads
  options?: { includeTests?: boolean; testFiles?: string[]; hosts?: HostItem[]; checkHost?: boolean; marks?: Marks },
): string {
  // The modules whose tests are built: only their test blocks' imports are
  // part of the program.
  const tested = new Set(options?.includeTests ? options.testFiles ?? [entryPath] : [])
  // A module that only the tests of a module not tested import was loaded
  // and checked for those tests, and is no part of this build (12.4)
  const build = modulesOfTestBuild(loadedModules, entryPath, tested)
  // (each as it was checked: the tables are keyed by the nodes of that)
  const modules = new Map([...loadedModules].filter(([path]) => build.has(path)).map(([path, loaded]) => [path, { ...loaded, module: checkedModules.get(path)?.module ?? loaded.module }]))
  const checkResults = new Map([...checkedModules].filter(([path]) => build.has(path)))
  // Build name map: for each module, collect function/global names and mangle them
  const nameMap = new Map<string, string>()
  const allCalls: TypeCheckResult['calls'] = new Map()
  const allConstants: TypeCheckResult['constants'] = new Map()
  const allFieldOrders: TypeCheckResult['fieldOrder'] = new Map()
  const allVariants: TypeCheckResult['variants'] = new Map()
  const allPayloads: TypeCheckResult['payloads'] = new Map()
  const allCells: TypeCheckResult['cells'] = new Map()
  const allWritable: TypeCheckResult['writable'] = new Set()


  // Build per-module name mappings
  const perModuleNameMap = new Map<string, Map<string, string>>()
  // Each module's exported functions by the name they are exported under,
  // which is what an importer names: not always the name of the function.
  const perModuleExports = new Map<string, Map<string, string>>()
  hostEntered = new WeakSet()
  checkHost = !!options?.checkHost
  trustChecked = !!options?.includeTests
  castChecks.clear()
  marks = options?.marks ?? null
  // Each module's prefix, empty for the entry's
  const prefixes = new Map<string, string>()
  for (const [path, loaded] of modules) {
    // Two modules with one file name have two prefixes: the checker
    // numbers the second (lib~2), and names it so in its own names.
    const prefix = path === entryPath ? '' : (checkResults.get(path)?.tag || modulePrefix(path))
    prefixes.set(path, prefix)
    const modNameMap = new Map<string, string>()
    const modExports = new Map<string, string>()
    const funcNames = checkResults.get(path)?.funcNames
    for (const decl of loaded.module.decls) {
      if (decl.kind === 'FuncDecl' && decl.ident) {
        const known = funcNames?.get(decl) ?? decl.ident
        modNameMap.set(known, prefix ? `${prefix}$${known}` : known)
      }
      if (path === entryPath && decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl') hostEntered.add(decl.item)
      if (decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl' && decl.item.ident) {
        const known = funcNames?.get(decl.item) ?? decl.item.ident
        const mangled = prefix ? `${prefix}$${known}` : known
        modNameMap.set(known, mangled)
        modExports.set(decl.name, mangled)
      }
      if (decl.kind === 'GlobalDecl' && decl.pattern.kind === 'IdentPattern') {
        const mangled = prefix ? `${prefix}$${decl.pattern.name}` : decl.pattern.name
        modNameMap.set(decl.pattern.name, mangled)
      }
      if (decl.kind === 'ExportDecl' && decl.item.kind === 'GlobalDecl' && decl.item.pattern.kind === 'IdentPattern') {
        const mangled = prefix ? `${prefix}$${decl.item.pattern.name}` : decl.item.pattern.name
        modNameMap.set(decl.item.pattern.name, mangled)
      }
      // A host function or global is imported by each module that imports
      // it, under the module's name for it: another module may import
      // another one, or the same one, under that name (7.1).
      if (decl.kind === 'ImportDecl' && !isSourceImport(decl.module) && prefix) {
        for (const item of decl.items) {
          const known = item.item.kind === 'ImportFunc' ? funcNames?.get(item.item) ?? item.item.ident ?? item.name
            : item.item.kind === 'ImportGlobal' ? item.item.ident : undefined
          if (known !== undefined) modNameMap.set(known, `${prefix}$${known}`)
        }
      }
    }
    for (const inst of checkResults.get(path)?.instances ?? []) {
      const name = inst.decl.ident as string
      modNameMap.set(name, prefix ? `${prefix}$${name}` : name)
    }
    for (const nested of checkResults.get(path)?.nested.values() ?? []) {
      modNameMap.set(nested.path, prefix ? `${prefix}$${nested.path}` : nested.path)
    }
    // A function a test declares, by the name the checker gives it, which
    // an instance given it calls (testIds)
    for (const [test, id] of testIds(loaded.module.decls)) {
      for (const item of test.children) {
        if (item.kind !== 'FuncDecl' || !item.ident || checkResults.get(path)?.nested.has(item)) continue
        const known = `${id}.${item.ident}`
        modNameMap.set(known, prefix ? `${prefix}$${known}` : known)
      }
    }
    perModuleNameMap.set(path, modNameMap)
    perModuleExports.set(path, modExports)
  }
  // Each module names the wasm globals of its own globals; a global imported
  // from another module is known by that module's names.
  const globals = new Map<string, string[]>()
  for (const [path, loaded] of modules) {
    const result = checkResults.get(path)
    if (result) claimGlobals(loaded.module, result.symbols, perModuleNameMap.get(path) ?? new Map(), globals)
  }
  for (const result of checkResults.values()) programGlobals.set(result.symbols, globals)

  // What each item of an import from another source module is in the WAT:
  // the other module's function or global.
  function sourceImportNames(decl: AST.ImportDecl, path: string): Map<AST.ImportItem, string> {
    const found = new Map<AST.ImportItem, string>()
    const depPath = resolveModulePath(decl.module, path, aliasesOf(loadedModules))
    const depNames = perModuleNameMap.get(depPath)
    if (!depNames) return found
    for (const item of decl.items) {
      const mangled = item.item.kind === 'ImportFunc' ? perModuleExports.get(depPath)?.get(item.name) ?? depNames.get(item.name)
        : item.item.kind === 'ImportGlobal' ? depNames.get(item.name) : undefined
      if (mangled) found.set(item, mangled)
    }
    return found
  }

  const testNames = testBuildNames(tested, modules, checkResults, sourceImportNames, globals, (path) => prefixes.get(path) ?? '')
  // A function a test imports from the host, by the name the checker gives
  // it as it does a function the test declares (testIds), which an instance
  // given it calls: the import's name in the WAT. One from another module is
  // given by that module's name for it (externs).
  for (const [path, loaded] of modules) {
    const own = perModuleNameMap.get(path)
    if (!own) continue
    for (const [test, id] of testIds(loaded.module.decls)) {
      for (const item of test.children) {
        if (item.kind !== 'ImportDecl' || isSourceImport(item.module)) continue
        for (const imported of item.items) {
          const wat = testNames.imports.get(imported)
          // One that cannot be called cannot be given either (unnamedImportWat)
          if (imported.item.kind !== 'ImportFunc' || (!imported.item.ident && unnamedImportWat(imported.name) !== imported.name)) continue
          if (wat !== undefined) own.set(`${id}.${importedAs(imported)}`, wat)
        }
      }
    }
  }

  // Build the full name map for each module: its own mangled names, and the
  // names its imports from other source modules give their mangled names.
  // What a test imports is named in the test only (emitTestDecl).
  function buildFullNameMap(path: string): Map<string, string> {
    const full = new Map<string, string>()
    const own = perModuleNameMap.get(path)
    if (own) for (const [k, v] of own) full.set(k, v)

    const loaded = modules.get(path)
    if (!loaded) return full
    const funcNames = checkResults.get(path)?.funcNames
    for (const decl of loaded.module.decls) {
      if (decl.kind !== 'ImportDecl' || !isSourceImport(decl.module)) continue
      for (const [item, mangled] of sourceImportNames(decl, path)) {
        if (item.item.kind === 'ImportFunc') full.set(funcNames?.get(item.item) ?? item.item.ident ?? item.name, mangled)
        if (item.item.kind === 'ImportGlobal') full.set(item.item.ident, mangled)
      }
    }
    // The functions of other modules the module calls by names of its own:
    // instances of the generics it imports, and in its instances the
    // functions other modules gave for comptime parameters. A host import
    // has the name it is imported by in every module.
    for (const [known, { module, name }] of checkResults.get(path)?.externs ?? []) {
      full.set(known, perModuleNameMap.get(module)?.get(name) ?? name)
    }
    return full
  }

  // One data section for the literals of all modules. A literal is known by
  // its offset in its own module's source, so each module has its own map
  // into the section: two modules with a literal at the same offset (or two
  // instances at the same private offset) must not read each other's data.
  const sources: { path: string; result: TypeCheckResult }[] = []
  for (const [path, result] of checkResults) {
    sources.push({ path, result })
    for (const [written, compiled] of result.calls) allCalls.set(written, compiled)
    for (const [expr, value] of result.constants) allConstants.set(expr, value)
    for (const [tuple, order] of result.fieldOrder) allFieldOrders.set(tuple, order)
    for (const [expr, k] of result.variants) allVariants.set(expr, k)
    for (const [call, payload] of result.payloads) allPayloads.set(call, payload)
    for (const [expr, cell] of result.cells) allCells.set(expr, cell)
    for (const expr of result.writable) allWritable.add(expr)
  }
  // The modules are laid out in the order the build without tests checks
  // them, which only the imports outside tests decide: a test's import of a
  // module checks that module earlier, and one that only tests import is not
  // in that build at all, and is laid out after the program's data (9.0).
  const programOrder = options?.includeTests ? modulesWithoutTests(loadedModules, entryPath) : null
  const rankOf = new Map(programOrder?.map((path, i) => [path, i]))
  if (programOrder) {
    const at = (path: string) => rankOf.get(path) ?? programOrder.length
    sources.sort((a, b) => at(a.path) - at(b.path))
  }
  // The inline functions the build puts in somewhere and the instances each
  // module leaves out of it (see untestedInstances), and those of the build
  // without tests: an inline function only tests put in lays its data out
  // after the program's, and one nothing puts in none (3.5).
  const allInline = new Map<string, InlineTarget>()
  for (const [path, result] of checkResults) inlineTargets(result, new Map(), buildFullNameMap(path), undefined, path, allInline)
  const rootsOf = (withTests: boolean, omitted: Map<string, Set<string>>): InlineRoot[] => [...checkResults].flatMap(([path, result]) => {
    const decls = modules.get(path)?.module.decls ?? []
    if (!withTests && programOrder && !rankOf.has(path)) return []
    const nameMap = buildFullNameMap(path)
    const funcs: InlineRoot[] = funcsInOrder(decls, result, omitted.get(path), path === entryPath).map((node) => ({ node, checkResult: result, nameMap }))
    if (!withTests || !tested.has(path)) return funcs
    // Each test by the names it calls things by: the module's, and what it
    // and the tests around it import (emitTestDecl)
    const testRoots = (node: AST.TestDecl, outer: Map<string, string>): InlineRoot[] => {
      const names = new Map(outer)
      for (const item of node.children) if (item.kind === 'ImportDecl') for (const [local, wat] of testImportNames(item, testNames)) names.set(local, wat)
      return [{ node, checkResult: result, nameMap: names }, ...node.children.flatMap((item) => (item.kind === 'TestDecl' ? testRoots(item, names) : []))]
    }
    return [...funcs, ...decls.flatMap((node) => (node.kind === 'TestDecl' ? testRoots(node, nameMap) : []))]
  })
  const { spliced, left } = inlineBuild((left) => rootsOf(true, left), allInline, (spliced) => untestedInstances(checkResults, tested, spliced))
  const withoutTests = options?.includeTests
    ? inlineBuild((left) => rootsOf(false, left), allInline, (spliced) => untestedInstances(checkResults, new Set(), spliced, true))
    : { spliced, left }
  const splicedWithoutTests = withoutTests.spliced
  const unsplicedOf = new Map([...checkResults].map(([path, result]) => [path, unsplicedIn(result, spliced, left.get(path))]))
  const fates = sources.map(({ path, result }) => {
    const fate = literalFates(modules.get(path)?.module, result, left.get(path), tested.has(path), !!options?.includeTests, withoutTests.left.get(path) ?? new Set())
    const unspliced = unsplicedOf.get(path) as (offset: number) => boolean
    const onlyTests = splicedWithoutTests === spliced ? () => false : unsplicedIn(result, splicedWithoutTests)
    const inline = (id: number) => (unspliced(id) ? 'none' : onlyTests(id) && fate(id) !== 'none' ? 'late' : fate(id))
    if (!programOrder || rankOf.has(path)) return inline
    return (id: number) => (inline(id) === 'none' ? 'none' : 'late')
  })
  const { dataBuilder, literalRefs: refsOfSource } = dataOf(sources.map(({ result }, i) => ({
    literals: result.literals.filter((lit) => fates[i](lit.id) !== 'none'),
    types: result.types,
  })), {
    calls: allCalls,
    constants: allConstants,
    fieldOrder: allFieldOrders,
    late: (source, id) => fates[source](id) === 'late',
    variants: allVariants,
    payloads: allPayloads,
    cells: allCells,
    writable: allWritable,
  }, sources.map(({ path }) => path))
  const literalRefsOf = new Map(sources.map(({ path }, i) => [path, refsOfSource[i]]))
  const refsOf = (path: string) => literalRefsOf.get(path) ?? new Map<number, DataRef>()
  for (const [path, loaded] of modules) {
    const result = checkResults.get(path)
    if (result) labelDataEntries(loaded.module, result, dataBuilder, refsOf(path))
  }
  const dataSection = dataBuilder.result()

  const parts: string[] = ['(module']
  const hostWrappers: string[] = []

  // Emit host imports — top-level always, test-scoped only for the modules
  // whose tests are built, named as testBuildNames says
  for (const [path, loaded] of modules) {
    const result = checkResults.get(path)
    if (!result) continue
    const modNameMap = buildFullNameMap(path)
    const ctx = createContext(result, refsOf(path), modNameMap, dataSection.totalSize)
    for (const decl of loaded.module.decls) {
      if (decl.kind === 'ImportDecl' && !isSourceImport(decl.module)) {
        for (const item of decl.items) {
          parts.push(inModule(path, () => importItemToWat(decl.module, item, ctx, unnamedImportName(item, result.funcNames, prefixes.get(path) ?? ''), hostWrappers, options?.hosts)))
        }
      }
    }
    if (!tested.has(path)) continue
    const testImports = (items: readonly AST.TestItem[]): void => {
      for (const item of items) {
        if (item.kind === 'TestDecl') testImports(item.children)
        if (item.kind !== 'ImportDecl' || isSourceImport(item.module)) continue
        for (const imported of item.items) parts.push(importItemToWat(item.module, imported, ctx, testNames.imports.get(imported), hostWrappers, options?.hosts))
      }
    }
    for (const decl of loaded.module.decls) if (decl.kind === 'TestDecl') testImports(decl.children)
  }

  if (options?.includeTests) {
    parts.push('  (import "test" "__assert_fail" (func $__assert_fail (param i32)))')
  }
  // The functions that check what imports are given come after every import
  parts.push(...hostWrappers)

  // Memory — at most one declaration program-wide
  let hasMemory = dataSection.totalSize > 0 || [...checkResults].some(([path, r]) => usesMemory(r, unsplicedOf.get(path)))
  let memDecl: ReturnType<typeof getMemoryDecl> = null
  let memDeclModule: string | null = null
  for (const [path, loaded] of modules) {
    if (hasMemoryDecl(loaded.module)) {
      if (memDeclModule !== null) {
        throw new Error(
          `Multiple memory declarations: '${basename(memDeclModule)}' and '${basename(path)}'. ` +
          `At most one module may declare memory.`
        )
      }
      hasMemory = true
      memDecl = getMemoryDecl(loaded.module)
      memDeclModule = path
    }
  }
  const memoryAt = parts.length
  if (hasMemory) parts.push(memoryDeclWat(memDecl, dataSection.totalSize, memDeclModule ?? undefined))

  // Emit functions from all modules. An inline function's calls, in any
  // module, are its body (3.5).
  const inline = new Map<string, InlineTarget>()
  for (const [path, result] of checkResults) {
    inlineTargets(result, refsOf(path), buildFullNameMap(path), dataSection.totalSize, path, inline)
    inlineBuilds.set(result, inline)
  }
  for (const [path, loaded] of modules) {
    const result = checkResults.get(path)
    if (!result) continue
    const modNameMap = buildFullNameMap(path)
    for (const fn of funcsInOrder(loaded.module.decls, result, left.get(path), path === entryPath)) {
      if (!fn.ident) continue
      const known = result.funcNames.get(fn) ?? fn.ident
      const watName = modNameMap.get(known) ?? known
      parts.push(inModule(path, () => funcToWat(fn, result, refsOf(path), modNameMap, watName, undefined, dataSection.totalSize)))
      parts.push(...inModule(path, () => nestedToWat(fn, result, refsOf(path), modNameMap, dataSection.totalSize)))
    }
    for (const fn of inlineOwners(loaded.module.decls, result, spliced, path === entryPath)) {
      parts.push(...inModule(path, () => nestedToWat(fn, result, refsOf(path), modNameMap, dataSection.totalSize)))
    }
  }

  // Emit globals from all modules
  for (const [path, loaded] of modules) {
    const result = checkResults.get(path)
    if (!result) continue
    const modNameMap = buildFullNameMap(path)
    const ctx = createContext(result, refsOf(path), modNameMap, dataSection.totalSize)
    for (const decl of loaded.module.decls) {
      const item = decl.kind === 'ExportDecl' ? decl.item : decl
      if (item.kind === 'GlobalDecl') parts.push(globalToWat(item, ctx))
    }
  }

  // Exports — only from entry module
  const entryModule = modules.get(entryPath)
  if (entryModule) {
    const entryNameMap = buildFullNameMap(entryPath)
    const entryResult = checkResults.get(entryPath)!
    const ctx = createContext(entryResult, refsOf(entryPath), entryNameMap, dataSection.totalSize)
    for (const decl of entryModule.module.decls) {
      if (decl.kind === 'ExportDecl' && decl.item.kind !== 'MemoryDecl' && !isSourceExport(decl)) {
        parts.push(exportToWat(decl, ctx, options?.hosts))
      }
    }
  }

  // Test functions (only in test mode)
  if (options?.includeTests) {
    for (const testFilePath of tested) {
      const testModule = modules.get(testFilePath)
      const testResult = checkResults.get(testFilePath)
      if (!testModule || !testResult) continue
      const ctx = createContext(testResult, refsOf(testFilePath), buildFullNameMap(testFilePath), dataSection.totalSize)
      for (const decl of testModule.module.decls) {
        if (decl.kind !== 'TestDecl') continue
        inModule(testFilePath, () => emitTestDecl(decl, ctx, testResult, refsOf(testFilePath), testNames, parts))
      }
    }
  }

  // Data section
  if (dataSection.totalSize > 0) {
    for (const seg of dataToWat(dataSection)) {
      parts.push(`  ${seg}`)
    }
  }

  parts.push(...wideHelpersFor(parts.join('\n')))
  if (parts.some(p => p.includes('$__mul_hi'))) {
    parts.push(MUL_HI_WAT)
  }
  parts.push(...castCheckFuncs())

  if (!hasMemory && needsMemory(parts)) parts.splice(memoryAt, 0, memoryDeclWat(memDecl, dataSection.totalSize))
  parts.push(')')
  if (marks) {
    marks = null
    return parts.join('\n')
  }
  const wat = tidyRawWat(parts.join('\n'))
  if (options?.includeTests) {
    return wat // caller uses testExports from the return
  }
  return wat
}

export function programToWatWithTests(
  modules: Map<string, LoadedModule>,
  checkResults: Map<string, TypeCheckResult>,
  entryPath: string,
  testFiles?: string[],
  options?: { checkHost?: boolean; marks?: Marks },
): { wat: string; testExports: string[]; testTitles: string[]; failureSites: FailureSite[] } {
  // testExports are the names the tests are exported under (test:<name>), in
  // the order to run them; testTitles are the names as written, nested ones
  // joined with ' > ', for display. failureSites: what fails
  // with a negative number (see failureSites).
  const testExports: string[] = []
  const testTitles: string[] = []
  const filesToTest = testFiles ?? [entryPath]
  for (const { exportName, title } of testsOfBuild(new Set(filesToTest), modules)) {
    testExports.push(exportName)
    testTitles.push(title)
  }
  failureSites = []
  const wat = programToWat(modules, checkResults, entryPath, { includeTests: true, testFiles: filesToTest, ...options })
  return { wat, testExports, testTitles, failureSites }
}
