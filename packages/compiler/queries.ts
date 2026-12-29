// Query layer for Encantis — pure functions over parsed/checked programs.
// Used by both the LSP server and the CLI.

import type * as AST from './ast'
import { importedAlone } from './ast'
import type { NestedFunc, TypeCheckResult, Symbol as CheckSymbol } from './checker'
import { typeKey, typecheck, declaredName, genericAround, genericDeclaring, fieldNamedAt, readAsModuleName, spellString, shownTypeText, INSTANCE_STRIDE, refusedBindingAt, isRefusedType, foreignVariantAt } from './checker'
import { parse } from './parser'
import { typeToString, type ResolvedType, type ResolvedField, byteSize, unwrap, isValueArray, enumText, variantSignature, typeEquals, type EnumRT, brandBase } from './types'
import { typeToWasm } from './codegen'
import { LineMap, type Position } from './position'
import { inCommentOrQuote } from './comments'
import {
  ownName,
  callOf,
  memberIn,
  instancesListed,
  listing,
  applicationsListed,
  identTypeAt,
  memberTypeAt,
  bindingTypeAt,
  type PerInstance,
  builtinAt,
} from './instances'
import { labelAt } from './branches'
import { resolve } from 'path'
import { readdir } from 'fs/promises'

export interface Location {
  offset: number
  length: number
}

export interface DefinitionResult {
  name: string
  location: Location
  // The file it is in, where that is another: a struct's field
  file?: string
}

export interface HoverResult {
  name: string
  type: string
  kind: string
  value?: string
  // The function a call at this name calls, where the name alone does not
  // say it: an instance of a generic (index_of(T = u32)), or the function a
  // comptime function parameter stands for
  calls?: string
  // For a method call x.f(a), the call it is: f(x, a)
  as?: string
  // What the name is in each instance there is: in a generic's body, of the
  // generic it is in; for a generic, its own instances; for a generic type
  // and its own names, its applications. Instances in which it is the same
  // are listed together, and `more` counts those past the ones listed.
  instances?: PerInstance[]
  more?: number
  // A nested function: the function whose body declares it (the generic,
  // for one in a generic's body), and what it captures, with what of that it
  // writes (reference 3.4)
  nestedIn?: string
  captures?: string
  // A variable a nested function uses, where it is used there: the function
  // that declares it
  capturedFrom?: string
}

// The field of an enum's payload declared or named at `start` (a named
// argument of a constructor, a part of a pattern by name), where this module
// declares it: the field, the offset of its declaration, and every place the
// module names it, the declaration among them, in order. The checker records
// the uses of fields (TypeCheckResult.fieldNames). Null where `start` names no
// such field, or names fields of more than one (in a generic's body).
export function payloadFieldNamed(module: AST.Module, checkResult: TypeCheckResult, start: number): { field: ResolvedField; declared: number; uses: number[] } | null {
  const declaredAt = (at: number): ResolvedField | null => {
    for (const decl of module.decls) {
      // An enum left out declares no fields: its name is the first one's
      if (decl.kind !== 'EnumDecl' || checkResult.leftOut.has(decl)) continue
      for (const [k, v] of decl.variants.entries()) {
        const j = (v.fields ?? []).findIndex((f) => f.ident !== null && (f.identSpan?.start ?? f.span.start) === at)
        if (j < 0) continue
        const sym = checkResult.symbols.get(decl.ident)
        const e = sym?.kind === 'type' ? unwrap(sym.type) : null
        return e?.kind === 'enum' ? e.variants[k].fields?.[j] ?? null : null
      }
    }
    return null
  }
  const named = [...new Set((checkResult.fieldNames.get(start) ?? []).filter((place) => place.file === null).map((place) => place.offset))]
  const declared = declaredAt(start) ? start : named.length === 1 ? named[0] : undefined
  const field = declared === undefined ? null : declaredAt(declared)
  if (declared === undefined || !field) return null
  const uses = fieldUses(checkResult, declared)
  return { field, declared, uses: uses.includes(declared) ? uses : [declared, ...uses].sort((a, b) => a - b) }
}

// The field the name at `start` declares or names, a struct's or an enum's
// payload's (in a generic's body, the one of each instance's struct): where
// each is declared, in this module (`file` null) or another, and every place
// the module names one, its declarations among them, in order. A named
// result is a variable of its function too, whose uses there are the field's.
export function fieldReferences(module: AST.Module, checkResult: TypeCheckResult, start: number): { declared: { file: string | null; offset: number }[]; uses: number[] } | null {
  const payload = payloadFieldNamed(module, checkResult, start)
  const declared = payload ? [{ file: null, offset: payload.declared }] : checkResult.fieldNames.get(start) ?? []
  if (declared.length === 0) return null
  return { declared, uses: fieldPlaces(checkResult, declared) }
}

// Every place a module names one of the fields declared at these places, in
// this module (`file` null) or another, its declarations among them, in order
export function fieldPlaces(check: FieldTables, declared: readonly { file: string | null; offset: number }[]): number[] {
  return fieldLocations(check, declared, 0).map((l) => l.offset)
}
export type FieldTables = Pick<TypeCheckResult, 'fieldNames' | 'references'> & Partial<Pick<TypeCheckResult, 'sameFields'>>

// The same, each as rename gives it: a result is a variable of its function
// too, and where a name is that alone it is no field. A field the module
// declares again, tied to another's by an import (sameFields), is the same.
export function fieldLocations(check: FieldTables, given: readonly { file: string | null; offset: number }[], length: number): RenameLocation[] {
  const declared = [...given]
  for (const [offset, theirs] of check.sameFields ?? []) {
    const tied = [{ file: null, offset }, ...theirs]
    if (tied.some((t) => declared.some((d) => d.file === t.file && d.offset === t.offset))) declared.push(...tied)
  }
  const own = declared.flatMap(({ file, offset }) => (file === null ? [offset] : []))
  const results = own.filter((at) => check.references.has(at))
  const variable = new Set(results.flatMap((at) => [at, ...(check.references.get(at) ?? [])]))
  const named = new Set(own.filter((at) => !variable.has(at)))
  for (const [at, fields] of check.fieldNames) {
    if (fields.some((f) => declared.some((d) => d.file === f.file && d.offset === f.offset))) named.add(at)
  }
  return [...new Set([...variable, ...named])].sort((a, b) => a - b).map((offset) => ({
    offset,
    length,
    ...(!variable.has(offset) ? { field: true as const } : named.has(offset) && !results.includes(offset) ? { both: true as const } : {}),
  }))
}

// Where the field the name at an offset declares or names is declared: a
// struct's, an enum's payload's, or a named result where its function declares
// or uses it. Null for any other name, a shorthand's (`x:`, the variable's) too.
export function fieldAt(source: string, module: AST.Module, checkResult: TypeCheckResult, offset: number): { name: string; declared: { file: string | null; offset: number }[] } | null {
  const name = nameAt(source, module, offset)
  const start = wordStart(source, offset)
  if (!name || leftOutNameAt(module, checkResult, start) || clashingVariantAt(module, checkResult, start) || labelAt(module, start)) return null
  const defined = definitionOf(source, module, checkResult, offset, name)
  if (defined !== undefined) return resultReferences(module, checkResult, defined) ? { name, declared: [{ file: null, offset: defined }] } : null
  const field = fieldReferences(module, checkResult, start)
  return field && { name, declared: field.declared }
}

// The same for a name defined at `defined`, where that declares a field: a
// named result
export function resultReferences(module: AST.Module, checkResult: TypeCheckResult, defined: number): number[] | null {
  const own = checkResult.fieldNames.get(defined)?.some((f) => f.file === null && f.offset === defined)
  return own ? fieldReferences(module, checkResult, defined)?.uses ?? null : null
}

// Whether the name written at `start` is a shorthand, `r:` in Rgb(r:, ...):
// the field of its name given the variable of its name, which is what it
// reads.
function shorthandAt(source: string, start: number, name: string): boolean {
  return /^:\s*[,)]/.test(source.slice(start + name.length))
}

// Whether `start` is where an enum left out, or a variant or a payload
// field of one, is named: one declared second to a declaration of its name,
// which declares nothing (2.9); or where a type left out so is. The editor
// answers nothing there, whatever else of the module is spelled like it.
export function leftOutNameAt(module: AST.Module, checkResult: TypeCheckResult, start: number): boolean {
  for (const item of module.decls) {
    const decl = item.kind === 'ExportDecl' ? item.item : item
    // A type declared second under a name another declaration has declares
    // nothing either: its name is no use of the first's
    if (decl.kind === 'TypeDecl' && checkResult.leftOut.has(decl) && decl.ident.span.start === start) return true
    // So does a generic type: its name is all it has between `func` and `(`
    if (decl.kind === 'TypeFuncDecl' && checkResult.leftOut.has(decl) && start > decl.span.start && start < (decl.params[0]?.span.start ?? decl.body.span.start)) return true
    if (decl.kind !== 'EnumDecl' || !checkResult.leftOut.has(decl) || start < decl.span.start || start >= decl.span.end) continue
    return decl.identSpan.start === start || decl.variants.some((v) => v.span.start === start || (v.fields ?? []).some((f) => f.ident !== null && (f.identSpan?.start ?? f.span.start) === start))
  }
  return false
}

// A variant of an enum the module declares, whose name an earlier
// declaration has (B's Red, where A's Red is declared first): the enum keeps
// it, and a pattern on a value of the enum finds it (2.9), while the name as
// a value is the earlier declaration's. Where it is declared, the patterns
// that name it, the enum and its place there; null where `start` is neither.
export function clashingVariantAt(module: AST.Module, checkResult: TypeCheckResult, start: number): { declared: number; uses: number[]; enumType: ResolvedType; index: number } | null {
  for (const item of module.decls) {
    const decl = item.kind === 'ExportDecl' ? item.item : item
    if (decl.kind !== 'EnumDecl' || checkResult.leftOut.has(decl)) continue
    const sym = checkResult.symbols.get(decl.ident)
    if (sym?.kind !== 'type' || unwrap(sym.type).kind !== 'enum') continue
    for (const [index, v] of decl.variants.entries()) {
      if (!checkResult.leftOut.has(v)) continue
      const uses: number[] = []
      for (const [p, k] of checkResult.patternVariants) {
        if (k !== index || (p.kind !== 'variant' && p.kind !== 'constructor')) continue
        const of = checkResult.patternEnums.get(p.span.start)
        if (of && foreignVariantAt(checkResult, p.span.start) && typeEquals(unwrap(of), unwrap(sym.type))) uses.push(p.span.start)
      }
      uses.sort((a, b) => a - b)
      if (v.span.start === start || uses.includes(start)) return { declared: v.span.start, uses, enumType: sym.type, index }
    }
  }
  return null
}

// A hover as one line of text, as the CLI prints it:
// local x: T — in index_of(T = u32): u32; in index_of(T = f64): f64
// A refused value has no type to show (type ''): its kind and name alone.
export function hoverText(r: HoverResult): string {
  const head = `${r.kind} ${r.name}${r.type ? `: ${r.type}` : ''}${r.value !== undefined ? ` = ${r.value}` : ''}`
  const parts = [
    ...(r.nestedIn !== undefined ? [`nested in ${r.nestedIn}`] : []),
    ...(r.captures !== undefined ? [`captures ${r.captures}`] : []),
    ...(r.capturedFrom !== undefined ? [`captured from ${r.capturedFrom}`] : []),
    ...(r.as !== undefined ? [r.as] : []),
    ...(r.calls !== undefined ? [`calls ${r.calls}`] : []),
    ...(r.instances ?? []).map((i) => `in ${i.in.join(', ')}: ${i.type}`),
    ...(r.more !== undefined ? [`and ${r.more} more instance${r.more === 1 ? '' : 's'}`] : []),
  ]
  return parts.length > 0 ? `${head} — ${parts.join('; ')}` : head
}

export interface SymbolInfo {
  name: string
  kind: string
  type: string
  offset: number
  length: number
  exported: boolean
  filePath?: string
}

export interface ReferenceResult {
  // Null where another module declares it: a field
  definition: Location | null
  references: Location[]
}

export interface SignatureInfo {
  name: string
  params: { name: string; type: string }[]
  returnType: string
}

// Find the identifier name at a byte offset by scanning the source
function identAtOffset(source: string, offset: number): string | null {
  if (offset < 0 || offset >= source.length) return null
  // A word of a comment or a string is text, not a name
  if (inCommentOrQuote(source, offset)) return null
  const ch = source[offset]
  if (!/[a-zA-Z_]/.test(ch)) return null
  const start = wordStart(source, offset)
  let end = offset
  while (end < source.length && /[a-zA-Z0-9_]/.test(source[end])) end++
  if (start >= end) return null
  const word = source.slice(start, end)
  // A keyword is no name. A declaration's first one is where the checker
  // records the declaration (func, export): by its place it would be
  // taken for the name declared after it.
  return DECLARATION_KEYWORDS.has(word) ? null : word
}

// The name at an offset: an identifier, or the name an import gives alone, in
// its quotes
function nameAt(source: string, module: AST.Module, offset: number): string | null {
  const ident = identAtOffset(source, offset)
  if (ident) return ident
  const start = wordStart(source, offset)
  return importedAloneAt(module, start) === start ? (/^[A-Za-z]\w*/.exec(source.slice(start))?.[0] ?? null) : null
}

// The keywords a declaration starts with (grammar `keyword`)
const DECLARATION_KEYWORDS: ReadonlySet<string> = new Set(['func', 'inline', 'export', 'data', 'def', 'global', 'memory', 'import', 'type', 'enum'])

// The offset at which the identifier around `offset` begins. A name starts
// with a letter: a minus before it negates it (-k).
export function wordStart(source: string, offset: number): number {
  let start = offset
  while (start > 0 && /[a-zA-Z0-9_]/.test(source[start - 1])) start--
  while (source[start] === '-' && /[a-zA-Z_]/.test(source[start + 1] ?? '')) start++
  return start
}

// The name a function is known by where its own name is written at `offset`
// in its declaration (a function, or an import of one, also inside a test):
// an import that cannot be called is known with a % first.
function declaredAt(module: AST.Module, checkResult: TypeCheckResult, offset: number, name: string): string | undefined {
  const decl = funcDeclaredAt(module, checkResult, offset, name)
  return decl && (checkResult.funcNames.get(decl) ?? name)
}

// The function or imported function whose name is written at `offset`
function funcDeclaredAt(module: AST.Module, checkResult: TypeCheckResult, offset: number, name: string): AST.FuncDecl | AST.ImportFunc | undefined {
  const find = (items: readonly (AST.Declaration | AST.TestItem)[]): AST.FuncDecl | AST.ImportFunc | undefined => {
    for (const item of items) {
      const decl = item.kind === 'ExportDecl' ? item.item : item
      if (decl.kind === 'TestDecl') {
        const found = find(decl.children)
        if (found) return found
      } else if (decl.kind === 'FuncDecl') {
        // One at the top of a test that uses the test's variables is a
        // nested function, found where its name is recorded
        if (checkResult.nested.has(decl)) continue
        if (decl.ident === name && offset >= decl.span.start && offset < decl.signature.span.start) return decl
      } else if (decl.kind === 'ImportDecl') {
        for (const { item: imported } of decl.items) {
          if (imported.kind === 'ImportFunc' && imported.ident === name && offset >= imported.span.start && offset < (imported.signature?.span.start ?? imported.span.end)) return imported
        }
      }
    }
    return undefined
  }
  return find(module.decls)
}

// Where the def or data whose name is written at `offset` is recorded: where
// its declaration starts. Also one a test declares, which by name would be
// the last of its name in the module (each test may declare its own).
function valueDeclaredAt(module: AST.Module, offset: number, name: string): number | undefined {
  const find = (items: readonly (AST.Declaration | AST.TestItem)[]): number | undefined => {
    for (const item of items) {
      const decl = item.kind === 'ExportDecl' ? item.item : item
      if (decl.kind === 'TestDecl') {
        const found = find(decl.children)
        if (found !== undefined) return found
      } else if ((decl.kind === 'DataDecl' || decl.kind === 'DefDecl') && decl.ident === name
        && offset > decl.span.start && offset < (decl.kind === 'DataDecl' && decl.type ? decl.type : decl.value).span.start) {
        return decl.span.start
      } else if (decl.kind === 'ImportDecl') {
        const def = decl.items.find(({ item }) => item.kind === 'ImportDef' && item.ident === name && offset >= item.span.start && offset < item.span.end)
        if (def) return def.item.span.start
      }
    }
    return undefined
  }
  return find(module.decls)
}

// Whether a parameter, local, loop variable or if-let binding is defined at
// `offset`: the checker recorded a definition there that is none of the
// module's names. Those are found by name, and a function's, a def's or a
// data's is recorded where its declaration starts, at a keyword.
function localDefinedAt(checkResult: TypeCheckResult, offset: number): boolean {
  return checkResult.references.has(offset) && ![...checkResult.symbolDefOffsets.values()].includes(offset)
}

// Where the name at `offset` is defined: exactly, when the checker recorded
// this position as a use or as a definition; by name otherwise, which finds
// the names of the module. A generic's own parameters and locals are never
// looked up by name: they are in no table of names, so the name would be some
// other function's, and a rename from it would edit that function. Nor is a
// field's name: fields are not followed, and by name a field would be the
// global or the parameter spelled like it.
function definitionOf(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
  name: string,
): number | undefined {
  const start = wordStart(source, offset)
  // The name of an import of it alone declares it, or is one more place of
  // the function an earlier import has (a generic is recorded where its
  // import starts, at the quote)
  if (importedAloneAt(module, start) === start) return checkResult.symbolRefs.get(start) ?? [start, start - 1].find((at) => checkResult.references.has(at))
  // A variant whose name an earlier declaration has is declared where its
  // enum declares it, and a pattern on the enum names it.
  const clash = clashingVariantAt(module, checkResult, start)
  if (clash) return clash.declared
  // A variant pattern's name that is a variant of an enum the module does
  // not declare is not declared here, whatever of the module is spelled like
  // it; nor is a variant of an enum left out.
  if (foreignVariantAt(checkResult, start) || leftOutNameAt(module, checkResult, start)) return undefined
  const decl = funcDeclaredAt(module, checkResult, start, name)
  if (decl) {
    // The same function imported again: its local name is one more place of
    // the first import's (the checker recorded it there)
    const again = checkResult.symbolRefs.get(start)
    if (again !== undefined) return again
    // A function a test declared under a module function's name (#74), or
    // under another test's, holds the name in the module's table: the
    // declaration written here is still its own, with its own uses.
    const def = checkResult.symbolDefOffsets.get(checkResult.funcNames.get(decl) ?? name)
    return def !== decl.span.start && checkResult.references.has(decl.span.start) ? decl.span.start : def
  }
  // A field of an enum's payload named before its value, `b: v` (a named
  // argument, a part of a pattern by name), is the field, whatever of the
  // module is spelled like it; a shorthand `b:` reads the variable b.
  if (!shorthandAt(source, start, name) && payloadFieldNamed(module, checkResult, start)) return undefined
  const value = valueDeclaredAt(module, start, name)
  if (value !== undefined && checkResult.references.has(value)) return value
  const exact = checkResult.symbolRefs.get(offset) ?? checkResult.symbolRefs.get(start)
  // A nested function of a generic's body is the body's own, whatever the
  // module or a test declares of the name, as hover has it
  if (exact !== undefined && nestedDefinedAt(checkResult, exact)) return exact
  if (exact !== undefined) return exact
  if (genericDeclaring(module, start, name)) {
    return checkResult.references.has(start) ? start : undefined
  }
  if (localDefinedAt(checkResult, start)) return start
  if (fieldNamedAt(module, start)) return undefined
  return checkResult.symbolDefOffsets.get(name)
}

export function gotoDefinition(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
): DefinitionResult | null {
  const name = nameAt(source, module, offset)
  if (!name) return null

  const label = labelAt(module, wordStart(source, offset))
  if (label) return { name, location: { offset: label.declared, length: name.length } }
  const defOffset = definitionOf(source, module, checkResult, offset, name) ?? payloadFieldNamed(module, checkResult, wordStart(source, offset))?.declared
  if (defOffset !== undefined) return { name, location: { offset: defOffset, length: name.length } }
  const field = fieldDeclared(checkResult, wordStart(source, offset))
  return field && { name, location: { offset: field.offset, length: name.length }, ...(field.file !== null ? { file: field.file } : {}) }
}

// Where the struct field a name at `start` names is declared (`p.q`, a field
// given by name, a part of a pattern), in this module (`file` null) or the
// one that declares the struct; null where it is a field of a different
// struct in each instance of a generic. So is a variant that a pattern names
// and this module has no name for, in the module of its enum.
export function fieldDeclared(checkResult: TypeCheckResult, start: number): { file: string | null; offset: number } | null {
  const variant = foreignVariantAt(checkResult, start)?.variant
  if (variant?.at) return variant.at
  const places = checkResult.fieldNames.get(start)
  return places?.length === 1 ? places[0] : null
}

// The type of the identifier used (not declared) at an offset.
const identExprType = identTypeAt

// What a parameter, a local or a use of one at an offset is: by the binding
// declared there (by a let, a for, an if let or a function's signature), or
// by the identifier used there.
const localType = bindingTypeAt

// The type of the field named at an offset after a point (`p.x`), as the
// checker typed the member.
const memberType = memberTypeAt

// How far the offsets of a generic's first instance lie from the generic's
// own. What a name in a generic's body is depends on the instance; the first
// one is the one that is shown. Undefined while nothing has called it.
function firstInstanceShift(checkResult: TypeCheckResult, generic: AST.FuncDecl): number | undefined {
  const first = checkResult.instances.find((inst) => inst.of === generic)
  return first && first.decl.span.start - generic.span.start
}

// The function a call at this name means, as the checker typed its callee:
// the instance of a generic, and for x.f(a) the function f. In a generic's body, as its first instance
// has it: the body's own nodes are never checked.
function calledType(module: AST.Module, checkResult: TypeCheckResult, offset: number): ResolvedType | undefined {
  const generic = genericAround(module, offset)
  const shift = generic && firstInstanceShift(checkResult, generic)
  const type = identExprType(checkResult, offset) ?? (shift ? identExprType(checkResult, offset + shift) : undefined)
  return type?.kind === 'func' ? type : undefined
}

// The nested function defined where its name is written at `defined`. In a
// generic's body, the first instance's stands for the generic's, as its
// names do in the editor.
function nestedDefinedAt(checkResult: TypeCheckResult, defined: number): NestedFunc | undefined {
  for (const nested of checkResult.nested.values()) {
    if (nested.nameAt % INSTANCE_STRIDE === defined) return nested
  }
  return undefined
}

// What hover says of a nested function where it is declared, called or given:
// its type, the function it is nested in, and what it captures. One in a
// generic's body is one in each instance: nested in the generic (its path
// with the generic's name for the instance's label), capturing the same
// variables in each, with its type as the generic writes it and, where the
// instances' differ, the type in each, those alike listed together.
function nestedHover(module: AST.Module, checkResult: TypeCheckResult, defined: number, nested: NestedFunc): Pick<HoverResult, 'type' | 'nestedIn' | 'captures' | 'instances' | 'more'> {
  const captured = capturesText(nested)
  const captures = captured === undefined ? {} : { captures: captured }
  const copies = [...checkResult.nested.values()].filter((n) => n.nameAt >= INSTANCE_STRIDE && n.nameAt % INSTANCE_STRIDE === defined)
  const generic = genericAround(module, defined)
  if (copies.length < 2 || !generic?.ident) {
    return { type: typeToString(nested.type), nestedIn: nestedParent(nested), ...captures }
  }
  const labelOf = (n: NestedFunc) => checkResult.instances[Math.floor(n.nameAt / INSTANCE_STRIDE) - 1]?.label ?? ''
  const label = labelOf(nested)
  const parent = nestedParent(nested)
  const nestedIn = label && parent.startsWith(label) ? `${generic.ident}${parent.slice(label.length)}` : parent
  if (new Set(copies.map((n) => typeToString(n.type))).size === 1) return { type: typeToString(nested.type), nestedIn, ...captures }
  // Written in terms of T: the signature the generic writes, as a type is
  // shown, from its own declaration (an instance's copy has T replaced)
  const { input, output, span } = (declStartingAt(generic.body, nested.decl.span.start % INSTANCE_STRIDE) ?? nested.decl).signature
  return { type: shownTypeText({ kind: 'FuncType', input, output, span }), nestedIn, ...captures, ...listing(copies, labelOf, (n) => typeToString(n.type)) }
}

// The function declared in `node` (a generic's body) that starts at `start`
function declStartingAt(node: unknown, start: number): AST.FuncDecl | undefined {
  if (Array.isArray(node)) {
    for (const n of node) {
      const found = declStartingAt(n, start)
      if (found) return found
    }
    return undefined
  }
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return undefined
  const { kind, span } = node as { kind?: string; span?: AST.Span }
  if (kind === 'FuncDecl' && span?.start === start) return node as AST.FuncDecl
  if (span && (start < span.start || start >= span.end)) return undefined
  for (const value of Object.values(node)) {
    const found = declStartingAt(value, start)
    if (found) return found
  }
  return undefined
}

// The innermost nested function whose declaration holds `offset`, of those
// outside a generic's body
function nestedAround(checkResult: TypeCheckResult, offset: number): NestedFunc | undefined {
  let found: NestedFunc | undefined
  for (const nested of checkResult.nested.values()) {
    const { start, end } = nested.decl.span
    if (offset < start || offset >= end || start >= INSTANCE_STRIDE) continue
    if (!found || start >= found.decl.span.start) found = nested
  }
  return found
}

// The function a nested function is declared in, as its path names it, or
// the test, as messages name it (test "t")
function nestedParent(nested: NestedFunc): string {
  return nested.shown.slice(0, nested.shown.length - nested.name.length - 1)
}

// What a nested function captures, as hover shows it: `center, compared
// (writes compared)`
function capturesText(nested: NestedFunc): string | undefined {
  if (nested.captures.length === 0) return undefined
  const names = nested.captures.map((v) => v.name).join(', ')
  return nested.writes.length > 0 ? `${names} (writes ${nested.writes.map((v) => v.name).join(', ')})` : names
}

// The function or test whose code holds `offset`, where the checker has not
// said which declares a variable there (varFrames)
function functionAround(module: AST.Module, checkResult: TypeCheckResult, offset: number): string | undefined {
  const nested = nestedAround(checkResult, offset)
  if (nested) return nested.shown
  const find = (items: readonly (AST.Declaration | AST.TestItem)[]): string | undefined => {
    for (const item of items) {
      const decl = item.kind === 'ExportDecl' ? item.item : item
      if (offset < decl.span.start || offset >= decl.span.end) continue
      if (decl.kind === 'FuncDecl') return decl.ident ?? undefined
      if (decl.kind === 'TestDecl') return find(decl.children) ?? `test ${spellString(decl.name)}`
    }
    return undefined
  }
  return find(module.decls)
}

export function hover(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
): HoverResult | null {
  const name = nameAt(source, module, offset)
  if (!name) return null

  // A generic's own names come before the module's. What one of them is
  // depends on the instance: it is shown with the type it is declared with,
  // in terms of the type parameters, and with what it is in each instance (in
  // each application, for a generic type's).
  const start = wordStart(source, offset)
  // A name of an enum left out declares nothing
  if (leftOutNameAt(module, checkResult, start)) return null
  // A variant whose name an earlier declaration has, as its enum has it
  const clash = clashingVariantAt(module, checkResult, start)
  if (clash) return { name, type: variantSignature((unwrap(clash.enumType) as EnumRT).variants[clash.index], typeToString(clash.enumType)), kind: 'variant', value: String(clash.index) }
  // A variant of an enum the module does not declare, as that enum has it
  const foreign = foreignVariantAt(checkResult, start)
  if (foreign) return { name, type: variantSignature(foreign.variant, typeToString(foreign.enumType)), kind: 'variant', value: String(foreign.index) }
  // A field after a point in a generic's body is a member in each instance.
  const member = memberIn(module, checkResult, start, shown)
  if (member?.type && member.kind) {
    const { kind, type, ...rest } = member
    return { name, type, kind, ...rest }
  }
  const generic = genericDeclaring(module, start, name)
  if (generic && !readAsModuleName(checkResult, start)) {
    const own = ownName(source, checkResult, generic, start, name, shown)
    if (!own?.type || !own.kind) return null
    const { kind, type, ...rest } = own
    return { name, type, kind, ...rest }
  }

  // A parameter or a local, where it is defined or used, is what the checker
  // recorded there, or else what it was defined as (where `set` assigns it),
  // and never a name of the module spelled the same (a global the parameter
  // is named like).
  const defined = checkResult.symbolRefs.get(start) ?? (checkResult.references.has(start) ? start : undefined)
  // A nested function, where it is declared, called or given
  const nested = defined === undefined ? undefined : nestedDefinedAt(checkResult, defined)
  if (nested && defined !== undefined) {
    const { type, ...shown } = nestedHover(module, checkResult, defined, nested)
    return { name, type, kind: 'func', ...shown }
  }
  // A def or a data block a test declares, where it is declared or used: the
  // test's own, which the checker keeps under its name and place (name$offset)
  const declaredHere = defined ?? valueDeclaredAt(module, start, name)
  const testOwn = declaredHere === undefined ? undefined : checkResult.symbols.get(`${name}$${declaredHere}`)
  // A function or a generic a test imports, where it is called: what the
  // call means (an instance's signature), or the import's own, as written
  // where a type of it did not resolve
  const imported = defined === undefined ? null : calledDecl(module, checkResult, start)
  const importedSym = imported?.kind === 'ImportFunc' ? checkResult.funcSyms.get(imported) : undefined
  if (imported && (importedSym?.kind === 'func' || importedSym?.kind === 'generic') && importedSym !== checkResult.symbols.get(name)) {
    const called = calledType(module, checkResult, start)
    const type = called ?? (importedSym.kind === 'func' ? importedSym.type : undefined)
    const refused = type?.kind === 'func' && [...type.params, ...type.returns].some((f) => isRefusedType(f.type))
    if (refused || !type) return { name, type: imported.signature ? `${importedSym.kind === 'generic' && !called ? 'generic ' : ''}func${writtenSignature(source, imported.signature)}` : symbolTypeString(importedSym, source), kind: importedSym.kind }
    return { name, type: typeToString(type), kind: importedSym.kind, ...(called ? callOf(source, module, checkResult, start, name) : {}) }
  }
  if (!testOwn && defined !== undefined && localDefinedAt(checkResult, defined)) {
    // A name of a refused pattern is a refused value, and so is a variable
    // given one or of a type that did not resolve: it has no type to show
    const type = localType(checkResult, start) ?? localType(checkResult, defined)
    if (refusedBindingAt(checkResult, defined) || isRefusedType(type)) return { name, type: '', kind: 'local' }
    // Used in a nested function that does not declare it: captured
    const user = nestedAround(checkResult, start)
    const from = user && (defined < user.decl.span.start || defined >= user.decl.span.end) ? checkResult.varFrames.get(defined) ?? functionAround(module, checkResult, defined) : undefined
    return type ? { name, type: typeToString(type) + typeCostAnnotation(type), kind: 'local', ...(from ? { capturedFrom: from } : {}) } : null
  }

  // A field of an enum's payload, where it is declared or named (a named
  // argument of a constructor, a part of a pattern by name)
  // A shorthand `r:` of an argument reads the variable r, which it is shown
  // as where there is one (a def, a global)
  const payloadField = shorthandAt(source, start, name) && checkResult.symbols.has(name) ? undefined : payloadFieldNamed(module, checkResult, start)?.field
  if (payloadField) return { name, type: typeToString(payloadField.type), kind: 'field' }

  // A field is not the module's name spelled like it: it is shown after a
  // point as the member's type, and not at all where a type declares it.
  if (defined === undefined && fieldNamedAt(module, start)) {
    const type = memberType(checkResult, start)
    return type ? { name, type: typeToString(type) + typeCostAnnotation(type), kind: 'field' } : null
  }

  // Check module-scope symbols first. A function is, at its own
  // declaration, the one declared there, and so is a test's import, and one
  // refused its name, which has a type of its own all the same (refusedOwn).
  const declaration = funcDeclaredAt(module, checkResult, start, name)
  const known = declaredAt(module, checkResult, start, name) ?? name
  const sym = testOwn ?? (declaration && (checkResult.funcSyms?.get(declaration) ?? checkResult.refusedOwn?.get(declaration)))
    ?? checkResult.symbols.get(known)
  // A function with a parameter or result of a type that did not resolve
  // has no type to show for it: its signature is shown as it is written.
  if (sym?.kind === 'func' && [...sym.type.params, ...sym.type.returns].some((f) => isRefusedType(f.type))) {
    const decl = (declaration?.kind === 'FuncDecl' ? declaration : undefined)
      ?? module.decls.map((d) => (d.kind === 'ExportDecl' ? d.item : d)).find((d): d is AST.FuncDecl => d.kind === 'FuncDecl' && (checkResult.funcNames.get(d) ?? d.ident) === known)
    if (decl) return { name, type: source.slice(decl.signature.span.start, decl.signature.span.end).replace(/\s+/g, ' '), kind: 'func' }
  }
  if (sym) {
    // A generic has a signature per instance. At a call the checker recorded
    // the one that call uses, as the type of the callee. With it go the
    // function called (the instance), for x.f(a) the call f(x, a), and in a
    // generic's body what each instance calls.
    if (sym.kind === 'generic' || sym.kind === 'func') {
      const called = calledType(module, checkResult, start)
      if (called) return { name, type: typeToString(called), kind: sym.kind, ...callOf(source, module, checkResult, start, name) }
    }
    // A def, a global or data of a refused value has no type or value to
    // show (data is a def whose value is its address)
    if ((sym.kind === 'def' || sym.kind === 'global') && isRefusedType(sym.type)) {
      return { name, type: '', kind: sym.kind === 'def' && sym.value.kind === 'data_ptr' ? 'data' : sym.kind }
    }
    const result: HoverResult = {
      name,
      type: symbolTypeString(sym, source),
      kind: sym.kind === 'def' && sym.value.kind === 'data_ptr' ? 'data' : sym.kind,
    }
    // A generic is shown with its instances, a generic type with its
    // applications.
    if (sym.kind === 'generic') Object.assign(result, instancesListed(checkResult, sym.decl))
    if (sym.kind === 'typefunc') Object.assign(result, applicationsListed(checkResult, sym.decl, shown))
    // A variant's value is its tag
    if (sym.kind === 'variant') result.value = String(sym.index)
    if (sym.kind === 'def') {
      if (sym.value.kind === 'int') result.value = sym.value.value.toString()
      if (sym.value.kind === 'float') result.value = sym.value.value.toString()
      if (sym.value.kind === 'bool') result.value = sym.value.value.toString()
    }
    return result
  }

  // Check type map for the identifier at this offset (params, locals, let bindings)
  const type = localType(checkResult, offset)
  if (type) {
    return {
      name,
      type: typeToString(type) + typeCostAnnotation(type),
      kind: 'local',
    }
  }

  // Check if this offset references a known symbol via symbolRefs
  const defOffset = checkResult.symbolRefs.get(offset)
  if (defOffset !== undefined) {
    for (const [symName, symOffset] of checkResult.symbolDefOffsets) {
      if (symOffset === defOffset) {
        const refSym = checkResult.symbols.get(symName)
        if (refSym) {
          return {
            name: declaredName(symName),
            type: symbolTypeString(refSym, source),
            kind: refSym.kind,
          }
        }
      }
    }
  }

  return null
}

export function findReferences(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
): ReferenceResult | null {
  const name = nameAt(source, module, offset)
  if (!name) return null

  // A name of an enum or a type left out declares nothing
  if (leftOutNameAt(module, checkResult, wordStart(source, offset))) return null
  // A variant whose name an earlier declaration has: the patterns that name it
  const clash = clashingVariantAt(module, checkResult, wordStart(source, offset))
  if (clash) return { definition: { offset: clash.declared, length: name.length }, references: clash.uses.map((r) => ({ offset: r, length: name.length })) }
  // A label: its do or loop, and the branches that name it
  const label = labelAt(module, wordStart(source, offset))
  if (label) {
    return {
      definition: { offset: label.declared, length: name.length },
      references: label.places.filter((at) => at !== label.declared).map((r) => ({ offset: r, length: name.length })),
    }
  }

  const defOffset = definitionOf(source, module, checkResult, offset, name)
  if (defOffset === undefined) {
    // A field: where its struct declares it, and every place the module
    // names it
    const field = fieldReferences(module, checkResult, wordStart(source, offset))
    if (!field) return null
    const own = field.declared.filter((d) => d.file === null).map((d) => d.offset)
    return {
      definition: own.length > 0 ? { offset: own[0], length: name.length } : null,
      references: field.uses.filter((at) => !own.includes(at)).map((r) => ({ offset: r, length: name.length })),
    }
  }

  const refs = resultReferences(module, checkResult, defOffset)?.filter((at) => at !== defOffset) ?? checkResult.references.get(defOffset) ?? []
  return {
    definition: { offset: defOffset, length: name.length },
    references: refs.map(r => ({ offset: r, length: name.length })),
  }
}

export interface RenameResult {
  oldName: string
  locations: RenameLocation[]
  // Why the name cannot be renamed here, where it cannot
  refused?: string
  // Where a field is declared, in this module (`file` null) or another: other
  // modules may name it too
  declared?: { file: string | null; offset: number }[]
  // The name is a label's (labels are a namespace of their own)
  label?: true
  // The name is imported alone (`"stone"`), so it is the name exported: one
  // of these locations is in the import's quotes. 'enum': an enum's name or
  // a variant's, which an import can give no other name
  alone?: true | 'enum'
}

export interface RenameLocation extends Location {
  // A field shorthand `count:` keeps its variable as `total: count`.
  field?: true
  // A named result used as both the field and the value keeps its shorthand.
  both?: true
}

export function rename(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
): RenameResult | null {
  const name = nameAt(source, module, offset)
  if (!name) return null

  // A label: where its do or loop names it and the branches that name it
  const label = labelAt(module, wordStart(source, offset))
  if (label) return { oldName: name, locations: label.places.map((at) => ({ offset: at, length: name.length })), label: true }

  // A variant whose name an earlier declaration has is renamed where its
  // enum declares it and in the patterns that name it: its name as a value
  // is the earlier one's, which keeps it.
  const clash = clashingVariantAt(module, checkResult, wordStart(source, offset))
  if (clash) return { oldName: name, locations: [clash.declared, ...clash.uses].map((at) => ({ offset: at, length: name.length })) }
  const foreign = foreignVariantAt(checkResult, wordStart(source, offset))
  if (foreign) {
    return { oldName: name, locations: [], refused: `'${name}' here is a variant of ${typeToString(foreign.enumType)} that this module does not declare: rename it where it is declared` }
  }
  const defOffset = definitionOf(source, module, checkResult, offset, name)
  if (defOffset === undefined) return renameField(source, module, checkResult, wordStart(source, offset), name)

  const refs = new Set(checkResult.references.get(defOffset) ?? [])
  const alone = importedAloneAt(module, defOffset)
  // (also where a function imported with its declaration is imported again)
  const named = alone !== undefined || [...refs].some((at) => importedAloneAt(module, at) === at)
  const sym = named ? checkResult.symbols.get(name) : undefined
  const enumName = sym?.kind === 'variant' || (sym?.kind === 'type' && unwrap(sym.type).kind === 'enum')
  const locations: RenameLocation[] = [
    { offset: alone ?? nameFrom(source, name, defOffset), length: name.length },
    ...[...refs].sort((a, b) => a - b).map(r => ({ offset: r, length: name.length })),
  ]
  // A result can be named both as a local and as a field at the call.
  const uses = fieldUses(checkResult, defOffset)
  const placed = new Map(locations.map(l => [l.offset, l]))
  for (const offset of uses) {
    const local = placed.get(offset)
    if (!local) locations.push({ offset, length: name.length, field: true })
    else if (offset !== defOffset) local.both = true
  }
  return { oldName: name, locations, ...(uses.length ? { declared: [{ file: null, offset: defOffset }] } : {}), ...(named ? { alone: enumName ? 'enum' as const : true as const } : {}) }
}

// What is said of renaming such a name where it is imported
export function renamedAlone(name: string, alone: true | 'enum'): string {
  const own = alone === 'enum' ? '' : `, or write its declaration after "${name}" to give it a name of its own here`
  return `'${name}' is imported by its name alone, which is the name it is exported by: rename it in the file that exports it${own}`
}

// Where the name of an import of a name alone is, for one defined at `defined`
export function importedAloneAt(module: AST.Module, defined: number): number | undefined {
  const find = (items: readonly (AST.Declaration | AST.TestItem)[]): number | undefined => {
    for (const decl of items) {
      const item = decl.kind === 'ImportDecl' ? decl.items.find((i) => importedAlone(i) && defined >= i.span.start && defined < i.span.end) : undefined
      const found = item ? item.item.span.start : decl.kind === 'TestDecl' ? find(decl.children) : undefined
      if (found !== undefined) return found
    }
    return undefined
  }
  return find(module.decls)
}

// The places that name the field this module declares where its name is
// written at `declared`, the declaration among them, in order
function fieldUses(checkResult: TypeCheckResult, declared: number): number[] {
  return [...checkResult.fieldNames]
    .filter(([, fields]) => fields.some(f => f.file === null && f.offset === declared))
    .map(([at]) => at)
    .sort((a, b) => a - b)
}

// Renaming the field named at `start`: where its struct declares it, in this
// module or another, and everywhere this module names it. Refused where the
// name in a generic body refers to different fields in each instance.
function renameField(source: string, module: AST.Module, checkResult: TypeCheckResult, start: number, name: string): RenameResult | null {
  const fields = checkResult.fieldNames.get(start)
  if (!fields || fields.length === 0) return null
  if (fields.length > 1) {
    return { oldName: name, locations: [], refused: `'${name}' here is a field of a different struct in each instance of the generic: rename it where each struct is declared` }
  }
  const [field] = fields
  if (field.file === null && checkResult.references.has(field.offset) && field.offset !== start) return rename(source, module, checkResult, field.offset)
  return { oldName: name, locations: fieldLocations(checkResult, fields, name.length), declared: fields }
}

// Where a name is written at a definition: a function's is recorded where its
// declaration starts (at `func`), an import's where its item does (at the
// name it is exported by, in quotes), and what is renamed is the name. The
// first time the name is written as a whole name from there, and not in
// quotes, or the offset itself.
function nameFrom(source: string, name: string, from: number): number {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const pattern = new RegExp(`(?<![A-Za-z0-9_"-])${escaped}(?![A-Za-z0-9_"-])`, 'g')
  pattern.lastIndex = from
  return pattern.exec(source)?.index ?? from
}

// The nested functions a function's body declares, each followed by its own
// (pre-order), named by their path. Found by syntax, so that a generic's
// are listed too, with the type of its first instance's where it has one.
function nestedSymbols(source: string, checkResult: TypeCheckResult, decl: AST.FuncDecl, path: string): SymbolInfo[] {
  const found: SymbolInfo[] = []
  const typed = new Map<number, NestedFunc>()
  for (const nested of checkResult.nested.values()) {
    const at = nested.decl.span.start % INSTANCE_STRIDE
    if (!typed.has(at)) typed.set(at, nested)
  }
  const walk = (node: unknown, within: string): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n, within)
      return
    }
    if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return
    const n = node as { kind?: string }
    if (n.kind === 'FuncDecl') {
      const inner = node as AST.FuncDecl
      if (!inner.ident) return
      const nested = typed.get(inner.span.start)
      const keyword = inner.identSpan ? null : /^(?:inline\s+)?func\s+/.exec(source.slice(inner.span.start, inner.span.start + 200))
      const at = inner.identSpan?.start ?? (keyword ? inner.span.start + keyword[0].length : inner.span.start)
      const name = `${within}.${inner.ident}`
      found.push({ name, kind: 'func', type: nested ? typeToString(nested.type) : '', offset: at, length: inner.ident.length, exported: false })
      walk(inner.body, name)
      return
    }
    for (const [k, v] of Object.entries(node)) if (k !== 'span' && k !== 'type' && k !== 'signature') walk(v, within)
  }
  walk(decl.body, path)
  return found
}

export function documentSymbols(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
): SymbolInfo[] {
  const symbols: SymbolInfo[] = []

  for (const decl of module.decls) {
    switch (decl.kind) {
      case 'FuncDecl':
        if (decl.ident) {
          const sym = checkResult.symbols.get(checkResult.funcNames.get(decl) ?? decl.ident)
          symbols.push({
            name: decl.ident,
            kind: 'func',
            type: sym ? symbolTypeString(sym, source, decl.signature) : '',
            offset: decl.span.start,
            length: decl.ident.length,
            exported: false,
          })
          symbols.push(...nestedSymbols(source, checkResult, decl, decl.ident))
        }
        break
      case 'TypeDecl':
        symbols.push({
          name: decl.ident.name,
          kind: 'type',
          type: '',
          offset: decl.span.start,
          length: decl.ident.name.length,
          exported: !!decl.exported,
        })
        break
      case 'EnumDecl': {
        // An enum, then its variants. One left out (declared second under a
        // name another declaration has) is not the type of that name.
        const sym = checkResult.leftOut.has(decl) ? undefined : checkResult.symbols.get(decl.ident)
        symbols.push({
          name: decl.ident,
          kind: 'type',
          type: sym ? symbolTypeString(sym, source) : '',
          offset: decl.identSpan.start,
          length: decl.ident.length,
          exported: !!decl.exported,
        })
        for (const v of decl.variants) {
          const variant = checkResult.symbols.get(v.name)
          symbols.push({
            name: v.name,
            kind: 'variant',
            type: variant?.kind === 'variant' ? symbolTypeString(variant, source) : '',
            offset: v.span.start,
            length: v.name.length,
            exported: !!decl.exported,
          })
        }
        break
      }
      case 'TypeFuncDecl': {
        const sym = checkResult.leftOut.has(decl) ? undefined : checkResult.symbols.get(decl.ident)
        symbols.push({
          name: decl.ident,
          kind: 'type',
          type: sym ? symbolTypeString(sym, source) : '',
          offset: decl.span.start,
          length: decl.ident.length,
          exported: false,
        })
        break
      }
      case 'DataDecl':
      case 'DefDecl': {
        const sym = checkResult.symbols.get(decl.ident)
        symbols.push({
          name: decl.ident,
          kind: decl.kind === 'DataDecl' ? 'data' : 'def',
          type: sym ? symbolTypeString(sym, source) : '',
          offset: decl.span.start,
          length: decl.ident.length,
          exported: false,
        })
        break
      }
      case 'GlobalDecl':
        if (decl.pattern.kind === 'IdentPattern') {
          const sym = checkResult.symbols.get(decl.pattern.name)
          symbols.push({
            name: decl.pattern.name,
            kind: 'global',
            type: sym ? symbolTypeString(sym, source) : '',
            offset: decl.span.start,
            length: decl.pattern.name.length,
            exported: false,
          })
        }
        break
      case 'ExportDecl': {
        const item = decl.item
        if (item.kind === 'FuncDecl' && item.ident) {
          const sym = checkResult.symbols.get(checkResult.funcNames.get(item) ?? item.ident)
          symbols.push({
            name: item.ident,
            kind: 'func',
            type: sym ? symbolTypeString(sym, source, item.signature) : '',
            offset: item.span.start,
            length: item.ident.length,
            exported: true,
          })
          symbols.push(...nestedSymbols(source, checkResult, item, item.ident))
        } else if (item.kind === 'TypeFuncDecl') {
          const sym = checkResult.leftOut.has(item) ? undefined : checkResult.symbols.get(item.ident)
          symbols.push({
            name: item.ident,
            kind: 'type',
            type: sym ? symbolTypeString(sym, source) : '',
            offset: item.span.start,
            length: item.ident.length,
            exported: true,
          })
        } else if (item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern') {
          const sym = checkResult.symbols.get(item.pattern.name)
          symbols.push({
            name: item.pattern.name,
            kind: 'global',
            type: sym ? symbolTypeString(sym, source) : '',
            offset: item.span.start,
            length: item.pattern.name.length,
            exported: true,
          })
        } else if (item.kind === 'DefDecl') {
          const sym = checkResult.symbols.get(item.ident)
          symbols.push({
            name: item.ident,
            kind: 'def',
            type: sym ? symbolTypeString(sym, source) : '',
            offset: item.span.start,
            length: item.ident.length,
            exported: true,
          })
        }
        break
      }
      case 'TestDecl': {
        // The nested functions of a test, of its nested tests and of the
        // functions it declares, named as messages name them (test "t".plus)
        const inTest = [...checkResult.nested.values()].filter((n) => n.decl.span.start >= decl.span.start && n.decl.span.end <= decl.span.end)
        for (const nested of inTest.sort((a, b) => a.nameAt - b.nameAt)) {
          symbols.push({ name: nested.shown, kind: 'func', type: typeToString(nested.type), offset: nested.nameAt, length: nested.name.length, exported: false })
        }
        break
      }
    }
  }

  return symbols
}

export function signatureHelp(
  source: string,
  module: AST.Module,
  checkResult: TypeCheckResult,
  offset: number,
): SignatureInfo | null {
  const name = nameAt(source, module, offset)
  if (!name) return null

  const start = wordStart(source, offset)
  // A builtin has the signature of its operands' types in this call
  const builtin = builtinAt(module, checkResult, start)?.type
  const sym = builtin ? undefined : checkResult.symbols.get(name)
  // A generic has the signature of the instance this call uses, which the
  // checker recorded as the type of the callee; of functions that share a
  // name, the call uses the one recorded there.
  // The same for a generic a test imports, of no module symbol
  const called = !sym || sym.kind === 'generic' || sym.kind === 'func' ? calledType(module, checkResult, start) : undefined
  // A nested function (a test's own too), and a function a test imports, by
  // where the call's name is defined
  const def = sym ? undefined : checkResult.symbolRefs.get(start) ?? (checkResult.references.has(start) ? start : undefined)
  const nested = def === undefined ? undefined : nestedDefinedAt(checkResult, def)
  const imported = def === undefined || nested ? undefined : calledDecl(module, checkResult, start)
  const importedSym = imported ? checkResult.funcSyms.get(imported) : undefined
  const own = nested?.type ?? (importedSym?.kind === 'func' ? importedSym.type : undefined)
  const ft = builtin ?? called ?? (sym?.kind === 'func' ? sym.type : own ?? null)
  if (ft?.kind !== 'func') return null

  // A parameter or a result of a type that did not resolve is shown as its
  // type is written (p: Nope), as the function hovers: at its name, and at a
  // call of it, as the function the call means declares it (a test's own
  // function, one of several of a name, the generic of an instance)
  const refused = [...ft.params, ...ft.returns].some((f) => isRefusedType(f.type))
  const decl = !refused ? null : nested?.decl ?? imported ?? (called ? calledDecl(module, checkResult, start) : funcDeclNamed(module, name))
  return {
    name,
    params: ft.params.map((p, i) => ({
      name: p.name ?? '',
      type: writtenParam(source, decl, p, i),
    })),
    returnType: ft.returns.length === 0
      ? '()'
      : ft.returns.length === 1 && ft.returns[0].name
      ? `(${ft.returns[0].name}: ${writtenResult(source, decl, 0, ft.returns[0].type)})`
      : ft.returns.map((r, i) => r.name ? `${r.name}: ${writtenResult(source, decl, i, r.type)}` : writtenResult(source, decl, i, r.type)).join(', '),
  }
}

// A parameter's type as its declaration writes it, where it did not resolve:
// the parameter of its name (an instance has no comptime parameters), or the
// one at its place
export function writtenParam(source: string, decl: { signature: AST.FuncSignature | null } | null, param: { name?: string | null; type: ResolvedType }, i: number): string {
  const input = decl?.signature?.input
  const fields = input?.kind === 'CompositeType' ? input.fields : []
  const field = fields.find((f) => param.name && f.ident === param.name) ?? (fields.some((f) => f.comptime) ? undefined : fields[i])
  return field && isRefusedType(param.type) ? source.slice(field.type.span.start, field.type.span.end) : typeToString(param.type)
}

// A result's type as its declaration writes it, where it did not resolve
export function writtenResult(source: string, decl: { signature: AST.FuncSignature | null } | null, i: number, type: ResolvedType): string {
  const list = decl?.signature?.output
  const field = list?.kind === 'CompositeType' ? list.fields[i] : i === 0 ? null : undefined
  const at = field ? field.type : field === null ? list : undefined
  return at && isRefusedType(type) ? source.slice(at.span.start, at.span.end) : typeToString(type)
}

// The function a call at `offset` means, as the checker resolved its name:
// its declaration (or import), also one a test declares
export function calledDecl(module: AST.Module, checkResult: TypeCheckResult, offset: number): AST.FuncDecl | AST.ImportFunc | null {
  const def = checkResult.symbolRefs.get(offset)
  if (def === undefined) return null
  const nested = nestedDefinedAt(checkResult, def)
  if (nested) return nested.decl
  const find = (items: readonly (AST.Declaration | AST.TestItem)[]): AST.FuncDecl | AST.ImportFunc | null => {
    for (const item of items) {
      const decl = item.kind === 'ExportDecl' ? item.item : item
      if (decl.kind === 'TestDecl') {
        const found = find(decl.children)
        if (found) return found
      } else if (decl.kind === 'FuncDecl' && decl.span.start === def) return decl
      else if (decl.kind === 'ImportDecl') {
        for (const { item: imported } of decl.items) if (imported.kind === 'ImportFunc' && imported.span.start === def) return imported
      }
    }
    return null
  }
  return find(module.decls)
}

// The function a module declares under a name, exported or not
function funcDeclNamed(module: AST.Module, name: string): AST.FuncDecl | null {
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (item.kind === 'FuncDecl' && item.ident === name) return item
  }
  return null
}

export async function workspaceSymbols(
  rootDir: string,
  query?: string,
): Promise<SymbolInfo[]> {
  const files = await findEntsFiles(rootDir)
  const allSymbols: SymbolInfo[] = []

  for (const filePath of files) {
    const source = await Bun.file(filePath).text()
    const result = parse(source, { filePath })
    if (result.errors.length > 0 || !result.module) continue
    const check = typecheck(result.module)
    const syms = documentSymbols(source, result.module, check)
    for (const s of syms) {
      allSymbols.push({ ...s, filePath })
    }
  }

  if (query) {
    const q = query.toLowerCase()
    return allSymbols.filter(s => s.name.toLowerCase().includes(q))
  }
  return allSymbols
}

async function findEntsFiles(dir: string): Promise<string[]> {
  const files: string[] = []
  for (const entry of await readdir(dir, { withFileTypes: true, recursive: true })) {
    if (entry.name.endsWith('.ents')) {
      files.push(resolve(entry.parentPath, entry.name))
    }
  }
  return files.sort()
}

// A type as hover shows it, with what a value of it costs
function shown(type: ResolvedType): string {
  return typeToString(type) + typeCostAnnotation(type)
}

function typeCostAnnotation(type: ResolvedType): string {
  const u = unwrap(type)
  if (u.kind === 'array' && u.sizes && !u.sizes.includes('_')) {
    const size = byteSize(u)
    if (size !== null) return ` (${size} bytes)`
    // An array with no bytes (of host references) is its registers, as a
    // tuple is.
    if (isValueArray(u)) {
      const slots = typeToWasm(u).length
      if (slots > 1) return ` (${slots} slots)`
    }
  }
  if (u.kind === 'tuple') {
    const hasArray = u.fields.some(f => unwrap(f.type).kind === 'array')
    if (hasArray) {
      const size = byteSize(u)
      if (size !== null) return ` (${size} bytes)`
    }
    const slots = typeToWasm(u).length
    if (slots > 1) return ` (${slots} slots)`
  }
  return ''
}

// A signature as it is written: (p: Nope) -> (r: Nope)
function writtenSignature(source: string, { input, output }: AST.FuncSignature): string {
  // On one line, as a hover shows it, however many it is written over: a
  // line comment in it, which would run on over the rest, is left out
  const text = (from: number, to: number) => source.slice(from, to).replace(/(\/\*[\s\S]*?\*\/)|\/\/[^\n]*/g, (_, block) => block ?? '').replace(/\s+/g, ' ').replace(/\( /g, '(').replace(/ \)/g, ')').replace(/,\)/g, ')')
  const returns = output.kind === 'CompositeType' && output.fields.length === 0 ? '' : ` -> ${text(output.span.start, output.span.end)}`
  return `${text(input.span.start, input.span.end)}${returns}`
}

function symbolTypeString(sym: CheckSymbol, source?: string, signature?: AST.FuncSignature): string {
  // A generic has a signature per instance, not one of its own: what there is
  // to show is the one it was written with.
  if (sym.kind === 'generic') {
    const { start, end } = sym.decl.signature.span
    source = sym.owner.source ?? source
    return source ? `generic func${source.slice(start, end)}` : 'generic func'
  }
  // A generic type is a type once it is applied: until then, its declaration.
  if (sym.kind === 'typefunc') {
    const { start, end } = sym.decl.span
    source = sym.owner.source ?? source
    const params = source ? source.indexOf('(', start) : -1
    return params >= 0 && params < end ? `generic type${source?.slice(params, end)}` : 'generic type'
  }
  const base = typeToString(sym.type)
  if (sym.kind === 'func') {
    // A parameter or a result of a type that did not resolve has no type to
    // show: the signature is as it is written, as it hovers
    const refused = [...sym.type.params, ...sym.type.returns].some((f) => isRefusedType(f.type))
    return refused && source && signature ? `func${writtenSignature(source, signature)}` : base
  }
  // A refused value (a def or a global given one) has no type to show
  if (isRefusedType(sym.type) && (sym.kind === 'def' || sym.kind === 'global')) return ''
  // A variant: what it is constructed from, and its enum
  if (sym.kind === 'variant') {
    const e = unwrap(sym.type)
    return e.kind === 'enum' ? variantSignature(e.variants[sym.index], base) : base
  }
  // An enum is written out, and a brand is the type it is of (reference 2.13)
  if (sym.kind === 'type') {
    const u = unwrap(sym.type)
    if (sym.type.kind === 'named' && sym.type.brand?.opaque) return `brand ${u.kind === 'enum' ? enumText(u) : typeToString(brandBase(sym.type))}`
    return u.kind === 'enum' ? enumText(u) : base
  }
  return base + typeCostAnnotation(sym.type)
}
