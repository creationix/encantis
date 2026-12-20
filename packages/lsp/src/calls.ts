// =============================================================================
// Call hierarchy: which functions call a function, and which one calls
//
// A call is a place in code that names a function: f(x), x.f(), and f given
// to a generic, sort(xs, f), which calls it. They are the uses the checker
// recorded (TypeCheckResult.symbolRefs), each in the innermost function,
// test or other declaration that holds it (the type Set(u32, hash) does).
// =============================================================================

import { type ASTVisitor, type FuncSignature, type ImportDecl, type Module, walkModule, walkStatement } from '@encantis/compiler/ast';
import type { TypeCheckResult } from '@encantis/compiler/checker';
import { isSourceImport } from '@encantis/compiler/loader';
import { type DocumentSymbol, SymbolKind } from 'vscode-languageserver/lib/common/api';
import { outline } from './outline';
import { pieceAt } from './scan';

// What can call or be called: its declaration and its name, by offsets
export interface Holder {
  name: string;
  kind: SymbolKind;
  detail?: string;
  // The name a function is exported by
  exported?: string;
  start: number;
  end: number;
  nameAt: number;
  nameEnd: number;
}

// The function called: by where its name is declared in this module, or by
// the URI of the file it is imported from and the name that file exports it by
export type Target = { at: number } | { uri: string; name: string };

export interface Call {
  from: Holder;
  at: number;
  length: number;
  to: Target;
}

// The declarations of a module that can call or be called, each before those
// inside it: its functions, also those it imports from the host, its tests,
// and its types and globals. A function's detail is its signature as written.
export function holdersOf(module: Module, text: string): Holder[] {
  const signatures = new Map<number, string>();
  const add = (at: number, { span }: FuncSignature) => signatures.set(at, text.slice(span.start, span.end).replace(/\s+/g, ' '));
  const imported = new Map<number, FuncSignature>();
  const addImports = (decl: ImportDecl) => {
    for (const { span, item } of decl.items) if (item.kind === 'ImportFunc') imported.set(span.start, item.signature);
  };
  const visitor: ASTVisitor = {
    visitFuncDecl: (decl) => { if (decl.identSpan) add(decl.identSpan.start, decl.signature); },
    visitImportDecl: addImports,
    visitTestDecl: (test) => {
      for (const child of test.children) {
        if (child.kind === 'TestDecl') visitor.visitTestDecl?.(child);
        else if (child.kind === 'ImportDecl') addImports(child);
        else if (child.kind !== 'DataDecl' && child.kind !== 'DefDecl') walkStatement(child, visitor);
      }
    },
  };
  walkModule(module, visitor);
  const exported = new Map(module.decls.flatMap((d) => (d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' && d.item.identSpan ? [[d.item.identSpan.start, d.name] as const] : [])));
  const holders: Holder[] = [];
  const flatten = (symbols: DocumentSymbol[], inImport: boolean) => {
    for (const { name, kind, range, selectionRange, children } of symbols) {
      if (kind === SymbolKind.Field || kind === SymbolKind.EnumMember) continue;
      const [start, end, nameAt, nameEnd] = [range.start, range.end, selectionRange.start, selectionRange.end].map((p) => p.character);
      const signature = imported.get(start);
      if (inImport && signature) add(nameAt, signature);
      const detail = signatures.get(nameAt);
      const exportName = exported.get(nameAt);
      if (kind !== SymbolKind.Module && (!inImport || signature)) {
        holders.push({ name, kind, ...(detail ? { detail } : {}), ...(exportName !== undefined ? { exported: exportName } : {}), start, end, nameAt, nameEnd });
      }
      flatten(children ?? [], kind === SymbolKind.Module);
    }
  };
  // (an outline by offsets: all of the text as one line)
  flatten(outline(module, text, (offset) => ({ line: 0, character: offset })), false);
  return holders;
}

// The holder whose name is declared at an offset
export function holderNamedAt(holders: Holder[], at: number): Holder | undefined {
  return holders.find((h) => h.nameAt === at);
}

// What each function the module can name is, by where the checker records its
// definition. `uriOf` gives the URI of the file an import's path names.
function targetsOf(module: Module, holders: Holder[], uriOf: (path: string) => string | null): Map<number, Target> {
  const targets = new Map<number, Target>();
  const visit = (decl: { kind: string }) => {
    const d = decl as Module['decls'][number];
    if (d.kind === 'ExportDecl') visit(d.item);
    else if (d.kind === 'TestDecl') d.children.forEach(visit);
    else if (d.kind === 'FuncDecl' && d.identSpan) targets.set(d.span.start, { at: d.identSpan.start });
    else if (d.kind === 'ImportDecl') {
      for (const item of d.items) {
        if (item.item.kind !== 'ImportFunc') continue;
        const uri = isSourceImport(d.module) ? uriOf(d.module) : null;
        const host = holders.find((h) => h.start === item.span.start);
        const target = uri !== null ? { uri, name: item.name } : host && { at: host.nameAt };
        // (an imported generic is recorded where the item starts)
        if (target) targets.set(item.item.span.start, target).set(item.span.start, target);
      }
    }
  };
  module.decls.forEach(visit);
  // A nested function is recorded where its name is
  for (const h of holders) if (h.kind === SymbolKind.Function && !targets.has(h.nameAt)) targets.set(h.nameAt, { at: h.nameAt });
  return targets;
}

// Whether a method call in the text names a function of the module and is not
// among the calls found: one of a value whose type the check did not know
export function missesMethodCall(text: string, holders: Holder[], calls: Call[]): boolean {
  const names = new Set(holders.filter((h) => h.kind === SymbolKind.Function).map((h) => h.name));
  const found = new Set(calls.map((call) => call.at));
  for (const m of text.matchAll(/(?<=\.\s*)([a-z_]\w*)\s*\(/g)) if (names.has(m[1]) && !found.has(m.index) && !pieceAt(text, m.index)) return true;
  return false;
}

// The calls in a module, in the order they are written
export function callsOf(module: Module, check: TypeCheckResult, text: string, holders: Holder[], uriOf: (path: string) => string | null): Call[] {
  const targets = targetsOf(module, holders, uriOf);
  const calls: Call[] = [];
  const imports = module.decls.filter((d) => d.kind === 'ImportDecl');
  for (const [at, declared] of check.symbolRefs) {
    const to = targets.get(declared);
    if (!to || at >= text.length) continue;
    // The innermost is the last of those that hold it
    let from: Holder | undefined;
    for (const h of holders) if (h.start <= at && at < h.end) from = h;
    // (the name of an import, where it is written, is no call)
    const length = /^\w+/.exec(text.slice(at, at + 200))?.[0].length;
    if (from && length && from.nameAt !== at && !imports.some(({ span }) => span.start <= at && at < span.end)) calls.push({ from, at, length, to });
  }
  return calls.sort((a, b) => a.at - b.at);
}
