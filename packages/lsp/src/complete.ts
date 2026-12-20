// =============================================================================
// Completion and signature help
//
// Asked while a line is being written, when the text seldom parses: the
// analysis of the text as it is leaves out the declaration being written
// (see recoverParse), and what that declaration has declared so far is known
// from the last analysis of the text when all of it parsed. A name is looked
// up as the text names it, from the place asked at, not by a hint there.
// =============================================================================

import type { Field, FuncDecl, Module, Type } from '@encantis/compiler/ast';
import { BUILTIN_NAMES, declaredName, INSTANCE_STRIDE, isRefusedType, type TypeCheckResult, typecheck, typeText } from '@encantis/compiler/checker';
import { formatLine } from '@encantis/compiler/formatter';
import { bindingTypeAt, BUILTIN_SIGNATURES } from '@encantis/compiler/instances';
import type { MetaOutput, MetaSymbol } from '@encantis/compiler/meta';
import { parse } from '@encantis/compiler/parser';
import { signatureHelp as calledSignature } from '@encantis/compiler/queries';
import { inClass, isOptional, isValueArray, pointer, primitive, PRIMITIVE_NAMES, type ResolvedType, slice, typeToString, unwrap, viewable, viewOf } from '@encantis/compiler/types';
import { type CompletionItem, CompletionItemKind, MarkupKind, type SignatureHelp } from 'vscode-languageserver/lib/common/api';
import { pieceAt } from './scan';
import { BUILTIN_DOCS, BUILTINS, CONVERSIONS, KEYWORDS, REMOVED, TYPE_DOCS } from './words';
import { labelsAround } from '@encantis/compiler/branches';

// An analysis to look names up in: its text, module, checker result and meta
export interface Source {
  text: string;
  module: Module;
  check: TypeCheckResult;
  meta: MetaOutput;
}

const MODULE_KINDS: MetaSymbol['kind'][] = ['func', 'type', 'unique', 'global', 'data', 'def', 'variant'];
const OWN_KINDS: MetaSymbol['kind'][] = ['param', 'local', 'typeparam', 'comptime'];

const ITEM_KIND: Record<MetaSymbol['kind'], CompletionItemKind> = {
  func: CompletionItemKind.Function,
  type: CompletionItemKind.Struct,
  unique: CompletionItemKind.Struct,
  global: CompletionItemKind.Variable,
  local: CompletionItemKind.Variable,
  param: CompletionItemKind.Variable,
  data: CompletionItemKind.Constant,
  def: CompletionItemKind.Constant,
  typeparam: CompletionItemKind.TypeParameter,
  comptime: CompletionItemKind.Function,
  variant: CompletionItemKind.EnumMember,
};

function offsetOf(text: string, pos: string): number {
  const [line, character] = pos.split(':').map(Number);
  let at = 0;
  for (let i = 0; i < line; i++) {
    const next = text.indexOf('\n', at);
    if (next < 0) return text.length;
    at = next + 1;
  }
  return at + character;
}

// Whether a place is in a comment or a literal, where nothing is completed
export function inCommentOrLiteral(text: string, offset: number): boolean {
  if (offset === 0) return false;
  const piece = pieceAt(text, offset - 1);
  if (!piece) return false;
  if (piece.kind === 'comment' && text.startsWith('//', piece.start)) return offset <= piece.end;
  return offset < piece.end || piece.open;
}

// The function an offset of a source is in, also an exported one and one a
// test declares
function functionAt(module: Module, offset: number, slack = 0): FuncDecl | null {
  let found: FuncDecl | null = null;
  const visit = (decls: readonly { kind: string }[]) => {
    for (const decl of decls) {
      const d = decl as { kind: string; item?: { kind: string }; children?: { kind: string }[]; span: { start: number; end: number } };
      const func = d.kind === 'FuncDecl' ? (d as unknown as FuncDecl) : d.kind === 'ExportDecl' && d.item?.kind === 'FuncDecl' ? (d.item as unknown as FuncDecl) : null;
      if (func && offset > func.span.start && offset <= func.span.end + slack) found = func;
      if (d.kind === 'TestDecl' && d.children) visit(d.children);
    }
  };
  visit(module.decls);
  return found;
}

// The source that knows the declarations around an offset of the text: the
// analysis of the text as it is, where it answers there, or the last one of
// the text when it parsed, where the text up to the function asked in is as
// it was then. `slack` is how much longer the text has grown since: what ends
// after the place asked at in that analysis can end that much later now.
type Found = { source: Source; func: FuncDecl | null; slack: number };

function sourceFor(text: string, offset: number, current: Source | null, parsed: Source | null, answers: (offset: number) => boolean): Found | null {
  if (current && answers(offset)) return { source: current, func: functionAt(current.module, offset), slack: 0 };
  if (parsed) {
    const slack = Math.max(0, text.length - parsed.text.length);
    const func = functionAt(parsed.module, offset, slack);
    if (!func || text.slice(0, func.span.start) === parsed.text.slice(0, func.span.start)) return { source: parsed, func, slack };
  }
  return current ? { source: current, func: null, slack: 0 } : null;
}

// What a local is seen in, from where it is declared to the end of the
// innermost block, for, if or match arm it is declared in. The name an if let
// binds, in the branch's head, is seen in its branch alone: not in an elif or
// else after it.
const SCOPES = new Set(['Block', 'ForStmt', 'IfExpr']);

function scopeOf(func: FuncDecl, at: number): { start: number; end: number } {
  const scope = { start: at, end: func.span.end };
  const visit = (node: unknown): void => {
    if (!node || typeof node !== 'object') return;
    if (Array.isArray(node)) {
      for (const each of node) visit(each);
      return;
    }
    const n = node as { kind?: string; span?: { start: number; end: number }; pattern?: unknown; thenBranch?: { span: { start: number; end: number } } };
    if (n.span && (at < n.span.start || at >= n.span.end)) return;
    if ((n.kind === 'IfExpr' || n.kind === 'ElifBranch') && n.pattern && n.thenBranch && at < n.thenBranch.span.start) {
      scope.start = n.thenBranch.span.start;
      scope.end = n.thenBranch.span.end;
      return;
    }
    if (n.span && n.kind && SCOPES.has(n.kind) && n.span.end < scope.end) scope.end = n.span.end;
    for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value);
  };
  visit(func.body);
  return scope;
}

// The parameters and locals declared in a function before an offset and
// seen there, the latest of each name: what a name there means
function ownNames(source: Source, func: FuncDecl | null, offset: number, slack = 0): Map<string, { symbol: MetaSymbol; at: number }> {
  const names = new Map<string, { symbol: MetaSymbol; at: number }>();
  if (!func) return names;
  for (const symbol of source.meta.symbols) {
    // _ binds nothing: it is no name to read
    if (!OWN_KINDS.includes(symbol.kind) || symbol.name === '_') continue;
    const at = offsetOf(source.text, symbol.def);
    if (at < func.span.start || at >= offset) continue;
    if (symbol.kind === 'local') {
      const scope = scopeOf(func, at);
      if (offset < scope.start || scope.end + slack <= offset) continue;
    }
    const known = names.get(symbol.name);
    if (!known || known.at < at) names.set(symbol.name, { symbol, at });
  }
  return names;
}

function moduleNames(sources: (Source | null)[]): Map<string, { symbol: MetaSymbol; source: Source }> {
  const names = new Map<string, { symbol: MetaSymbol; source: Source }>();
  for (const source of sources) {
    if (!source) continue;
    for (const symbol of source.meta.symbols) {
      if (MODULE_KINDS.includes(symbol.kind) && !names.has(symbol.name)) names.set(symbol.name, { symbol, source });
    }
  }
  return names;
}

function typeOf(source: Source, symbol: MetaSymbol): string {
  // A refused value has no type to show
  if (symbol.refused) return '';
  const type = source.meta.types[symbol.type]?.type;
  return type ? formatLine(type) : '';
}

// A type is an enum where its name is one, as the outline has it
function kindOf(symbol: MetaSymbol, source: Source): CompletionItemKind {
  const declared = symbol.kind === 'type' ? source.check.symbols.get(symbol.name) : undefined;
  return declared?.kind === 'type' && unwrap(declared.type).kind === 'enum' ? CompletionItemKind.Enum : ITEM_KIND[symbol.kind];
}

function item(symbol: MetaSymbol, source: Source, sort: string): CompletionItem {
  const detail = typeOf(source, symbol);
  return {
    label: symbol.name,
    kind: kindOf(symbol, source),
    ...(detail ? { detail } : {}),
    ...(symbol.doc ? { documentation: { kind: MarkupKind.Markdown, value: symbol.doc } } : {}),
    sortText: `${sort}${symbol.name}`,
  };
}

// What to complete at an offset of the text: after a point, the members of
// what is before it; elsewhere, the names seen there, the builtins, the
// primitive types and the keywords.
export function complete(text: string, offset: number, current: Source | null, parsed: Source | null, answers: (offset: number) => boolean): CompletionItem[] {
  if (inCommentOrLiteral(text, offset)) return [];
  let start = offset;
  while (start > 0 && /[A-Za-z0-9_]/.test(text[start - 1])) start--;
  // After a number's digits, a point starts its fraction.
  if (/^[0-9]/.test(text.slice(start, offset))) return [];
  if (text[start - 1] === '.') return members(text, start - 1, current, parsed, answers);

  const found = sourceFor(text, start, current, parsed, answers);
  const items: CompletionItem[] = [];
  const seen = new Set<string>();
  const add = (entry: CompletionItem) => {
    if (seen.has(entry.label)) return;
    seen.add(entry.label);
    items.push(entry);
  };
  // Prioritize conversion keywords after an operand.
  const previous = /([\w]+|[)\]}'"]|\.\*)\s+$/.exec(text.slice(0, start))?.[1];
  if (previous && (!KEYWORDS.has(previous) || ['true', 'false', 'none'].includes(previous))) {
    for (const [label, documentation] of CONVERSIONS) add({ label, kind: CompletionItemKind.Keyword, documentation, sortText: `0${label}` });
  }
  // After break or continue, the labels of the dos and loops around it
  if (previous === 'break' || previous === 'continue') {
    const module = (found?.source ?? current ?? parsed)?.module;
    for (const { name, target } of module ? labelsAround(module, start, previous) : []) {
      add({ label: name, kind: CompletionItemKind.Reference, detail: target.kind === 'DoStmt' ? `do ${name}` : `loop ${name}`, sortText: `0${name}` });
    }
  }
  if (found) {
    for (const { symbol } of ownNames(found.source, found.func, start, found.slack).values()) add(item(symbol, found.source, '0'));
  }
  for (const { symbol, source } of moduleNames([found?.source ?? null, current, parsed]).values()) add(item(symbol, source, '1'));
  for (const name of BUILTIN_NAMES) {
    add({
      label: name,
      kind: CompletionItemKind.Function,
      detail: BUILTINS[name] ?? 'builtin',
      ...(BUILTIN_DOCS[name] ? { documentation: BUILTIN_DOCS[name] } : {}),
      sortText: `2${name}`,
    });
  }
  for (const name of [...PRIMITIVE_NAMES]) add({ label: name, kind: CompletionItemKind.Keyword, detail: TYPE_DOCS[name] ?? 'type', sortText: `3${name}` });
  for (const name of [...KEYWORDS, 'unreachable']) if (!REMOVED.has(name)) add({ label: name, kind: CompletionItemKind.Keyword, sortText: `4${name}` });
  return items;
}

// A generic's parameters as written, but for its comptime ones
function runtimeParams(decl: FuncDecl): Field[] {
  const input = decl.signature.input;
  return input.kind === 'CompositeType' ? input.fields.filter((f) => !f.comptime && f.type.kind !== 'TypeType') : [];
}

// The function a module declares under a name, exported or not
function funcNamed(module: Module, name: string): FuncDecl | null {
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl;
    if (item.kind === 'FuncDecl' && item.ident === name) return item;
  }
  return null;
}

// A generic's result as written, or '' for none
function outputText(decl: FuncDecl): string {
  const output = decl.signature.output;
  if (output.kind === 'CompositeType' && output.fields.length === 0) return '';
  return typeText(output);
}

// A generic's signature as written, but for its comptime parameters
function genericSignature(decl: FuncDecl): string {
  const params = runtimeParams(decl).map((p) => `${p.ident ? `${p.ident}: ` : ''}${typeText(p.type)}`);
  const output = outputText(decl);
  return `(${params.join(', ')})${output ? ` -> ${output}` : ''}`;
}

// The steps from a name to the point before what is completed:
// `a.b[i].` is a, then .b, then an index, and `a[i..j].` a, then a range,
// with where its brackets end and whether it has a bound
type Step = { field: string } | { index: true } | { range: { end: number; bound: boolean } } | { deref: true };

function chainBefore(text: string, dot: number): { head: string; at: number; steps: Step[] } | null {
  const steps: Step[] = [];
  let i = dot;
  for (;;) {
    if (text[i - 1] === ']') {
      // An index, its brackets balanced, or a range where it has its own ..
      let depth = 0;
      let ranged = false;
      let j = i - 1;
      for (; j >= 0; j--) {
        if (text[j] === ']') depth++;
        else if (text[j] === '[' && --depth === 0) break;
        else if (depth === 1 && text[j] === '.' && text[j - 1] === '.' && !pieceAt(text, j)) ranged = true;
      }
      if (j < 0) return null;
      steps.unshift(ranged ? { range: { end: i, bound: text.slice(j + 1, i - 1).trim() !== '..' } } : { index: true });
      i = j;
      continue;
    }
    if (text[i - 1] === '*' && text[i - 2] === '.') {
      steps.unshift({ deref: true });
      i -= 2;
      continue;
    }
    let s = i;
    while (s > 0 && /[A-Za-z0-9_]/.test(text[s - 1])) s--;
    const word = text.slice(s, i);
    if (!/^[A-Za-z_]/.test(word)) return null;
    if (text[s - 1] === '.') {
      steps.unshift({ field: word });
      i = s - 1;
      continue;
    }
    return { head: word, at: s, steps };
  }
}

// Whether what a step reaches lies in memory, and can be written there: what
// a pointer or a slice reaches does, and so does a part of what does. A part
// of a value held in registers doesn't.
function heldAfter(type: ResolvedType, held: { mutable: boolean } | null): { mutable: boolean } | null {
  const t = unwrap(type);
  if (t.kind !== 'pointer' && t.kind !== 'slice') return held;
  return t.optional ? null : { mutable: !!t.mutable };
}

function step(type: ResolvedType, by: Step): ResolvedType | null {
  const t = unwrap(type);
  if ('deref' in by) return t.kind === 'pointer' ? t.pointee : null;
  if ('range' in by) return null;
  if ('index' in by) {
    const of = t.kind === 'pointer' ? unwrap(t.pointee) : t;
    if (of.kind === 'array' || of.kind === 'slice') return of.element;
    return t.kind === 'pointer' ? t.pointee : null;
  }
  const inner = t.kind === 'pointer' ? unwrap(t.pointee) : t;
  if (inner.kind === 'tuple') return inner.fields.find((f) => f.name === by.field)?.type ?? null;
  return null;
}

// What a range of a slice, or of an array or many-pointer a pointer reaches,
// is: a slice, or an optional one where it may be none (reference 4.8). One
// of a value held in registers is an error, and so is one of a *[!]T.
function rangeOf(type: ResolvedType, held: { mutable: boolean } | null, mayBeNone: () => boolean): ResolvedType | null {
  const t = unwrap(type);
  if (isOptional(type)) return null;
  if (t.kind === 'slice') return slice(t.element, t.mutable, mayBeNone());
  const of = t.kind === 'pointer' ? unwrap(t.pointee) : t;
  const mutable = t.kind === 'pointer' ? !!t.mutable : held?.mutable;
  if (of.kind !== 'array' || mutable === undefined) return null;
  if (of.sizes === null) return slice(of.element, mutable);
  return isValueArray(of) ? slice(of.element, mutable, mayBeNone()) : null;
}

// Whether the range from `at` to `end` of the text may be none, which what
// the code before it compared decides: as the checker finds it in the text
// without the point being written and the name after it. That is the last
// text that parsed, where the point is the first edit since. Where the
// checker has no answer (the text does not parse, or a generic's body that
// nothing instantiates), it is taken to fit.
function rangeMayBeNone(text: string, dot: number, at: number, end: number, parsed: Source | null): boolean {
  const without = text.slice(0, dot) + text.slice(dot).replace(/^\.[A-Za-z0-9_]*/, '');
  let check = parsed?.text === without ? parsed.check : null;
  if (!check) {
    const { module } = parse(without);
    if (!module) return false;
    check = typecheck(module, { source: without });
  }
  for (const [node, type] of check.exprTypes) {
    if (node.kind === 'SliceExpr' && node.span.start % INSTANCE_STRIDE === at && node.span.end % INSTANCE_STRIDE === end) return isOptional(type);
  }
  return false;
}

// The type a name has at an offset of the text: a parameter or local
// declared before it in its function, also one declared on a line of the text
// no analysis has seen yet, or else a name of the module
function nameType(text: string, source: Source, func: FuncDecl | null, name: string, offset: number, depth = 0, slack = 0): ResolvedType | null {
  const own = ownNames(source, func, offset, slack).get(name);
  const written = depth < 4 ? writtenLet(text, func, name, offset) : null;
  if (written && (!own || written.at > own.at)) {
    const type = writtenType(text, source, func, written, depth);
    if (type) return type;
  }
  if (own) return bindingTypeAt(source.check, own.at) ?? null;
  const symbol = source.check.symbols.get(name);
  return symbol && 'type' in symbol ? (symbol.type as ResolvedType) : null;
}

// The last `let name` written before an offset, in the function it is in:
// where it is, and its type or value as written
function writtenLet(text: string, func: FuncDecl | null, name: string, offset: number): { at: number; type?: string; value?: string } | null {
  const from = func ? func.span.start : Math.max(0, text.lastIndexOf('\nfunc', offset), text.lastIndexOf('\nexport', offset));
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const pattern = new RegExp(`\\blet\\s+${escaped}(?![A-Za-z0-9_])\\s*(?::\\s*([^=\\n]+?))?\\s*=\\s*([^\\n;]+)`, 'g');
  pattern.lastIndex = from;
  let found: { at: number; type?: string; value?: string } | null = null;
  for (let m = pattern.exec(text); m && m.index < offset; m = pattern.exec(text)) {
    found = { at: m.index, type: m[1]?.trim(), value: m[2]?.trim() };
  }
  return found;
}

function writtenType(text: string, source: Source, func: FuncDecl | null, written: { at: number; type?: string; value?: string }, depth: number): ResolvedType | null {
  // A type written as a name: a type of the module
  if (written.type) {
    const symbol = /^[A-Z][A-Za-z0-9_]*$/.test(written.type) ? source.check.symbols.get(written.type) : undefined;
    return symbol?.kind === 'type' ? symbol.type : null;
  }
  const value = written.value ?? '';
  // A call: what the function returns, and a generic's result as its
  // declaration writes it, with the comptime arguments written here
  const call = /^([a-z][A-Za-z0-9_]*)\((.*)\)\s*$/.exec(value);
  if (call) {
    const symbol = source.check.symbols.get(call[1]);
    if (symbol?.kind === 'func') return symbol.type.returns.length === 1 ? symbol.type.returns[0].type : null;
    if (symbol?.kind === 'generic') return genericResult(symbol.decl, splitArguments(call[2]), source.check);
    return null;
  }
  // A name and its fields: what the last field is
  const chain = /^([a-z][A-Za-z0-9_]*)((?:\.[a-z][A-Za-z0-9_]*)*)\s*$/.exec(value);
  if (!chain) return null;
  let type = nameType(text, source, func, chain[1], written.at, depth + 1);
  for (const field of chain[2].split('.').filter((f) => f)) type = type && step(type, { field });
  return type;
}

// What a receiver is matched with a function's first parameter by, past
// pointers: a struct by the names of its fields (a generic type's
// application is its body, Vec(u32) a (ptr, len, cap)), anything else by
// how it is written
// The fields' types count, but for a generic's parameter (writtenKey), whose
// fields' types are written with its type parameters.
function receiverKey(type: ResolvedType, typed = true): string {
  let t = unwrap(type);
  while (t.kind === 'pointer') t = unwrap(t.pointee);
  if (t.kind === 'tuple' && t.fields.length > 0 && t.fields.every((f) => f.name)) {
    return `fields:${t.fields.map((f) => (typed ? `${f.name}:${typeToString(f.type)}` : f.name)).join(',')}`;
  }
  return shape(typeToString(t));
}

// The same for a generic's parameter as written, where its type is not
// resolved: a generic type applied (Vec(T)) is the fields of its body. A
// type parameter (T) takes anything, and matches no receiver in particular.
function writtenKey(type: Type, check: TypeCheckResult): string | null {
  let t = type;
  while (t.kind === 'PointerType' || t.kind === 'OptionalType') t = t.kind === 'PointerType' ? t.pointee : t.type;
  if (t.kind === 'TypeApply') {
    const symbol = check.symbols.get(t.name);
    if (symbol?.kind === 'typefunc' && symbol.decl.body.kind === 'CompositeType') {
      const names = symbol.decl.body.fields.map((f) => f.ident);
      if (names.length > 0 && names.every((n) => n)) return `fields:${names.join(',')}`;
    }
    return t.name;
  }
  if (t.kind === 'TypeRef') {
    const symbol = check.symbols.get(t.name);
    return symbol?.kind === 'type' ? receiverKey(symbol.type, false) : null;
  }
  return shape(typeText(t));
}

// The arguments of a call as written, split at its own commas
function splitArguments(written: string): string[] {
  const args: string[] = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < written.length; i++) {
    const ch = written[i];
    if (ch === '(' || ch === '[' || ch === '{') depth++;
    else if (ch === ')' || ch === ']' || ch === '}') depth--;
    else if (ch === ',' && depth === 0) {
      args.push(written.slice(from, i).trim());
      from = i + 1;
    }
  }
  if (written.trim()) args.push(written.slice(from).trim());
  return args;
}

// Each whole name in a type as written replaced by what it is given
function substituted(written: string, given: Map<string, string>): string {
  return written.replace(/[A-Za-z_][A-Za-z0-9_]*/g, (name) => given.get(name) ?? name);
}

// What a generic returns as its declaration writes it, with these arguments
// given for its comptime parameters: enough of a type to list its fields and
// to find its methods (a generic type's body, its fields' types written out)
function genericResult(decl: FuncDecl, args: string[], check: TypeCheckResult): ResolvedType | null {
  const input = decl.signature.input;
  const given = new Map<string, string>();
  if (input.kind === 'CompositeType') {
    input.fields.forEach((param, i) => {
      if (param.comptime && param.ident && args[i] !== undefined) given.set(param.ident, args[i]);
    });
  }
  const output = decl.signature.output;
  return writtenAsType(output.kind === 'CompositeType' && output.fields.length === 1 ? output.fields[0].type : output, given, check);
}

function writtenAsType(type: Type, given: Map<string, string>, check: TypeCheckResult): ResolvedType | null {
  switch (type.kind) {
    case 'PointerType': {
      const pointee = writtenAsType(type.pointee, given, check);
      return pointee && { kind: 'pointer', pointee, ...(type.mutable ? { mutable: true } : {}) };
    }
    case 'TypeRef': {
      const name = given.get(type.name) ?? type.name;
      if (PRIMITIVE_NAMES.has(name)) return { kind: 'primitive', name } as ResolvedType;
      const symbol = check.symbols.get(name);
      return symbol?.kind === 'type' ? symbol.type : null;
    }
    case 'TypeApply': {
      const symbol = check.symbols.get(type.name);
      if (symbol?.kind !== 'typefunc' || symbol.decl.body.kind !== 'CompositeType') return null;
      const own = new Map<string, string>();
      symbol.decl.params.forEach((param, i) => {
        const arg = type.args[i];
        if (param.ident && arg && arg.kind !== 'ValueArg') own.set(param.ident, substituted(typeText(arg), given));
      });
      const fields = symbol.decl.body.fields.map((field) => ({
        name: field.ident,
        type: { kind: 'named', name: substituted(typeText(field.type), own), type: { kind: 'void' } } as ResolvedType,
      }));
      return { kind: 'tuple', fields };
    }
    default:
      return null;
  }
}

// A type as written, past pointers and optionals, and whether its elements
// can be written (see takesWritten)
function shape(written: string): string {
  return written.replace(/^(?:\?|\*mut\s+|\*)+/, '').replace(/^(\[\*?\])mut\s+/, '$1');
}

// The slice a receiver is given as, where a slice is taken: itself, or that
// of the array a pointer reaches
function asSlice(type: ResolvedType): ResolvedType {
  const t = unwrap(type);
  const of = t.kind === 'pointer' ? unwrap(t.pointee) : null;
  return t.kind === 'pointer' && of?.kind === 'array' && isValueArray(of) ? slice(of.element, t.mutable, t.optional) : type;
}

// Whether a generic's parameter that is a slice of any element, `xs: []T`,
// takes a receiver: one whose elements are of T's class, and written to
// where the parameter writes them
function takesSliceOfAny(decl: FuncDecl, param: Field, receiver: ResolvedType): boolean {
  const type = param.type.kind === 'OptionalType' ? param.type.type : param.type;
  if (type.kind !== 'IndexedType' || type.size !== null || type.manyPointer || type.specifiers.length > 0 || type.element.kind !== 'TypeRef') return false;
  const { name } = type.element;
  const input = decl.signature.input;
  const of = input.kind === 'CompositeType' ? input.fields.find((f) => f.comptime && f.ident === name)?.type : undefined;
  const given = unwrap(asSlice(receiver));
  if (of?.kind !== 'TypeType' || of.joined || given.kind !== 'slice') return false;
  return (!of.class || inClass(given.element, of.class)) && (!type.mutable || !!given.mutable) && (!given.optional || !!type.optional || param.type.kind === 'OptionalType');
}

// A function that writes a slice's elements takes no slice of constant ones
function takesWritten(param: ResolvedType, receiver: ResolvedType): boolean {
  const [to, from] = [unwrap(param), unwrap(asSlice(receiver))];
  return to.kind !== 'slice' || from.kind !== 'slice' || !to.mutable || !!from.mutable;
}

function members(text: string, dot: number, current: Source | null, parsed: Source | null, answers: (offset: number) => boolean): CompletionItem[] {
  const chain = chainBefore(text, dot);
  if (!chain) return [];
  const found = sourceFor(text, chain.at, current, parsed, answers);
  if (!found) return [];
  const { source, func, slack } = found;
  let type = nameType(text, source, func, chain.head, chain.at, 0, slack);
  let held: { mutable: boolean } | null = null;
  for (const by of chain.steps) {
    if (!type) return [];
    const of: ResolvedType = type;
    const within = held;
    held = heldAfter(of, within);
    type = 'range' in by ? rangeOf(of, within, () => by.range.bound && rangeMayBeNone(text, dot, chain.at, by.range.end, parsed)) : step(of, by);
  }
  if (!type) return [];
  // Of what may be none nothing is read: it is only given to a function that
  // takes it so
  const optional = isOptional(type);

  const items: CompletionItem[] = [];
  const field = (label: string, detail: string, sort = '0') => {
    items.push({ label, kind: CompletionItemKind.Field, detail, sortText: `${sort}${label}` });
  };
  if (!optional) {
    const t = unwrap(type);
    const inner = t.kind === 'pointer' ? unwrap(t.pointee) : t;
    if (inner.kind === 'tuple') {
      for (const [i, f] of inner.fields.entries()) field(f.name ?? String(i), typeToString(f.type));
    }
    // .* on a pointer to one value (a many-pointer is indexed instead), and
    // the memory of a pointer, a slice or an array read as another type
    if (t.kind === 'pointer' && !(inner.kind === 'array' && inner.sizes === null)) {
      items.push({ label: '*', kind: CompletionItemKind.Operator, detail: typeToString(t.pointee), sortText: '1*' });
    }
    // (a view keeps its source's extent; what has none to keep offers none)
    // A fixed array that lies in memory is viewed as the pointer to it.
    const viewedFrom = held && t.kind === 'array' && isValueArray(t) ? pointer(type, held.mutable) : type;
    for (const name of PRIMITIVE_NAMES) {
      const as = primitive(name as Parameters<typeof primitive>[0])
      const viewed = viewable(as) ? viewOf(viewedFrom, as) : null
      if (viewed) items.push({ label: name, kind: CompletionItemKind.TypeParameter, detail: `${typeToString(viewed)}: the memory read as ${name}`, sortText: `3${name}` });
    }
    if (inner.kind === 'slice' || inner.kind === 'array') {
      if (inner.kind === 'slice' || inner.sizes !== null) field('len', 'u32', '1');
      if (inner.kind === 'slice' || t.kind === 'pointer' || !isValueArray(inner)) field('ptr', `[*]${typeToString(inner.element)}`, '1');
    }
  }

  // Functions called as methods: x.f(a) is f(x, a), for an f whose first
  // parameter (past its comptime ones) takes what x is
  const receiver = receiverKey(type);
  const ranged = receiverKey(asSlice(type));
  const byNames = receiverKey(type, false);
  const seen = new Set(items.map((i) => i.label));
  for (const [key, symbol] of source.check.symbols) {
    const name = declaredName(key);
    // An instance of a generic (second<u32>) is no name to write.
    if (seen.has(name) || name.includes('<')) continue;
    let matches = false;
    let signature = '';
    if (symbol.kind === 'func' && !symbol.alias) {
      const param = symbol.type.params[0];
      matches = !!param && receiverKey(param.type) === (unwrap(param.type).kind === 'slice' ? ranged : receiver) && takesWritten(param.type, type) && (!optional || isOptional(param.type));
      signature = typeToString(symbol.type).replace(/^func/, '');
    } else if (symbol.kind === 'generic') {
      const param = runtimeParams(symbol.decl)[0];
      matches = !!param && ((writtenKey(param.type, source.check) === byNames && (!optional || param.type.kind === 'OptionalType')) || takesSliceOfAny(symbol.decl, param, type));
      signature = genericSignature(symbol.decl);
    }
    if (!matches) continue;
    seen.add(name);
    items.push({ label: name, kind: CompletionItemKind.Method, detail: signature, sortText: `2${name}` });
  }
  return items;
}

// The call an offset is in the arguments of: the name called, where it is,
// whether it is called as a method, and which argument the offset is in
function callAround(text: string, offset: number): { name: string; at: number; method: boolean; argument: number } | null {
  let depth = 0;
  let commas = 0;
  for (let i = offset - 1; i >= 0; i--) {
    const ch = text[i];
    if (ch === ')' || ch === ']' || ch === '}') depth++;
    else if (ch === '[' || ch === '{') {
      if (depth === 0) return null;
      depth--;
    } else if (ch === '(') {
      if (depth > 0) {
        depth--;
        continue;
      }
      let s = i;
      while (s > 0 && /[A-Za-z0-9_]/.test(text[s - 1])) s--;
      const name = text.slice(s, i);
      if (!/^[A-Za-z_]/.test(name)) return null;
      return { name, at: s, method: text[s - 1] === '.', argument: commas };
    } else if (ch === ',' && depth === 0) commas++;
    else if (ch === '\n' && /^\s*(?:export\s+|inline\s+)*(?:func|type|global|data|def|test|import)\b/.test(text.slice(i + 1, i + 40))) return null;
  }
  return null;
}

// The signature of the function whose arguments an offset is in, with the
// parameter the offset is at
export function signatureHelp(text: string, offset: number, current: Source | null, parsed: Source | null, answers: (offset: number) => boolean): SignatureHelp | null {
  if (inCommentOrLiteral(text, offset)) return null;
  const call = callAround(text, offset);
  if (!call) return null;
  const found = sourceFor(text, call.at, current, parsed, answers);
  if (!found) return null;
  const { source } = found;
  const symbol = source.check.symbols.get(call.name);
  let params: string[];
  let returns: string;
  // A function with a parameter or a result of a type that did not resolve
  // shows its signature as written, as it hovers
  const refused = symbol?.kind === 'func' && [...symbol.type.params, ...symbol.type.returns].some((f) => isRefusedType(f.type));
  const written = refused ? funcNamed(source.module, call.name) : null;
  // A name of no module function: a nested function, a test's own (12.4),
  // or a function or generic a test imports, as the checker found it there
  // A builtin's signature is that of this call, which only an analysis of
  // the text as it is has: while the call is written, the one for any operand.
  const builtin = !symbol && Object.hasOwn(BUILTIN_SIGNATURES, call.name) ? BUILTIN_SIGNATURES[call.name] : undefined;
  const scoped = symbol || (builtin && source !== current) ? null : calledSignature(source.text, source.module, source.check, call.at);
  if (written) {
    params = runtimeParams(written).map((p) => `${p.ident ? `${p.ident}: ` : ''}${typeText(p.type)}`);
    returns = outputText(written);
  } else if (symbol?.kind === 'func') {
    params = symbol.type.params.map((p) => (p.name ? `${p.name}: ${typeToString(p.type)}` : typeToString(p.type)));
    returns = symbol.type.returns.map((r) => (r.name ? `${r.name}: ${typeToString(r.type)}` : typeToString(r.type))).join(', ');
    if (symbol.type.returns.length === 1 && symbol.type.returns[0].name) returns = `(${returns})`;
  } else if (symbol?.kind === 'generic') {
    params = runtimeParams(symbol.decl).map((p) => `${p.ident ? `${p.ident}: ` : ''}${typeText(p.type)}`);
    returns = outputText(symbol.decl);
  } else if (scoped) {
    params = scoped.params.map((p) => (p.name ? `${p.name}: ${p.type}` : p.type));
    returns = scoped.returnType === '()' ? '' : scoped.returnType;
  } else if (builtin) {
    params = builtin.params.map((p) => (p.name ? `${p.name}: ${typeToString(p.type)}` : typeToString(p.type)));
    returns = typeToString(builtin.returns[0].type);
  } else if (call.name === 'sizeof' && !symbol) {
    params = ['T'];
    returns = 'u32';
  } else {
    return null;
  }
  const label = `${call.name}(${params.join(', ')})${returns ? ` -> ${returns}` : ''}`;
  let from = call.name.length + 1;
  const parameters = params.map((p) => {
    const range: [number, number] = [from, from + p.length];
    from += p.length + 2;
    return { label: range };
  });
  // Called as a method, the receiver is the first argument.
  const active = call.argument + (call.method ? 1 : 0);
  return { signatures: [{ label, parameters }], activeSignature: 0, activeParameter: Math.min(active, Math.max(0, parameters.length - 1)) };
}
