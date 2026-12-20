// =============================================================================
// The names files share: what a module exports, and what it imports from other
// source files, each with its uses in the module. The references and the
// renames that go from one file to another are found by them.
// =============================================================================

import type { ExportDecl, Module } from '@encantis/compiler/ast';
import type { TypeCheckResult } from '@encantis/compiler/checker';
import { getSourceImports } from '@encantis/compiler/loader';
import { findReferences } from '@encantis/compiler/queries';
import { nameAfter } from './scan';

// What is shared, known by the file that exports it and the name it is
// exported by. No file exports what it imports, so every file that has it
// names it this way.
export interface SharedName {
  uri: string;
  exported: string;
  // The name it has in this module, where it is declared or imported, and
  // the other places the name is written, in order
  name: string;
  at: number;
  uses: number[];
  // Where an import writes the name it is exported by: at its quote
  quoted?: number;
}

// Where a module's export of a name declares its name: the offset and the
// name, or the export's start for one with no name of its own (a memory).
export function exportedAt(module: Module, text: string, name: string): { offset: number; length: number } | null {
  const decl = module.decls.find((d): d is ExportDecl => d.kind === 'ExportDecl' && d.name === name);
  if (!decl) return null;
  const item = decl.item;
  const ident =
    item.kind === 'FuncDecl' || item.kind === 'TypeFuncDecl'
      ? item.ident
      : item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern'
        ? item.pattern.name
        : null;
  const offset = ident ? nameAfter(text, ident, item.span.start) : -1;
  return offset >= 0 && ident ? { offset, length: ident.length } : { offset: decl.span.start, length: 'export'.length };
}

// The names the module at `uri` shares. `uriOf` gives the URI of the file an
// import's path names.
export function sharedNames(module: Module, check: TypeCheckResult, text: string, uri: string, uriOf: (path: string) => string | null): SharedName[] {
  const usesOf = (at: number) => (findReferences(text, module, check, at)?.references ?? []).map((r) => r.offset).filter((r) => r !== at).sort((a, b) => a - b);
  const shared: SharedName[] = [];
  for (const decl of module.decls) {
    if (decl.kind !== 'ExportDecl' || decl.item.kind === 'MemoryDecl') continue;
    const found = exportedAt(module, text, decl.name);
    if (!found || found.offset === decl.span.start) continue;
    const { offset: at, length } = found;
    shared.push({ uri, exported: decl.name, name: text.slice(at, at + length), at, uses: usesOf(at) });
  }
  for (const decl of getSourceImports(module, true)) {
    const from = uriOf(decl.module);
    if (from === null) continue;
    for (const { name: exported, item, span } of decl.items) {
      const quoted = span.start;
      // (an import with no name here is at the name it is exported by)
      const name = item.ident ?? /^"[^"]*"/.exec(text.slice(quoted, quoted + 300))?.[0] ?? '';
      const at = item.ident ? nameAfter(text, item.ident, item.span.start) : quoted;
      shared.push({ uri: from, exported, name, at, uses: item.ident ? usesOf(at) : [], quoted });
    }
  }
  return shared;
}
