// =============================================================================
// The names files share: what a module exports, and what it imports from other
// source files, each with its uses in the module. The references and the
// renames that go from one file to another are found by them.
// =============================================================================

import type { ExportDecl, Module } from '@encantis/compiler/ast';
import type { TypeCheckResult } from '@encantis/compiler/checker';
import { typecheck } from '@encantis/compiler/checker';
import { getSourceImports, isSourceImport, resolveModulePath } from '@encantis/compiler/loader';
import { parse } from '@encantis/compiler/parser';
import { findReferences } from '@encantis/compiler/queries';
import { fileOf, pathFor, sameFileSystem, uriFor } from './paths';
import { recoverParse } from './recover';
import { nameAfter, pieces } from './scan';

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

// The shared name written at `start`
export function sharedNamed(shared: SharedName[], start: number): SharedName | null {
  return shared.find((s) => s.at === start || s.quoted === start || s.uses.includes(start)) ?? null;
}

// The source files a text that does not parse imports, as far as an import
// of one can be read in it: a module's path in double quotes after `import`,
// with nothing but space and comments between. An import in a comment is
// none. (Part of a module that recovery left out, where nothing else says
// what it imports.)
export function importedIn(text: string): string[] {
  const found: string[] = [];
  // The code before the next piece, its comments left out
  let code = '';
  let at = 0;
  for (const piece of pieces(text, text.length)) {
    code += text.slice(at, piece.start);
    at = piece.end;
    if (piece.kind === 'comment') continue;
    if (piece.kind === 'quoted' && !piece.open && text[piece.start] === '"' && /(?<![A-Za-z0-9_])import\s*$/.test(code)) {
      const spec = text.slice(piece.start + 1, piece.end - 1);
      if (isSourceImport(spec)) found.push(spec);
    }
    code = '';
  }
  return found;
}

// A file as far as it parses, checked on its own and not in its program: an
// import names what it imports, and a method call names its function also
// where the type of its receiver is another file's, and not known here
export function checkedAlone(text: string): { module: Module; check: TypeCheckResult } | null {
  const parsed = parse(text);
  const recovered = parsed.module ? null : recoverParse(text, parse, parsed);
  const module = parsed.module ?? recovered?.module;
  return module ? { module, check: typecheck(module, { source: recovered?.text ?? text }) } : null;
}

// The files a name is looked for in, by their URIs: the language server's
// are the workspace's, an open one as the editor has it, and the commands'
// are a folder's (disk.ts)
export interface Files {
  list(): Promise<string[]>;
  read(uri: string): Promise<string | null>;
  shared(uri: string): Promise<SharedName[]>;
}

// The files that import a file and what it exports by a name, or may
export async function importersOf(files: Files, uri: string, exported: string): Promise<string[]> {
  const own = fileOf(uri);
  const isOwn = (other: string) => other === uri || fileOf(other) === own;
  const found: string[] = [];
  for (const other of await files.list()) {
    const path = pathFor(other);
    if (path === null || !sameFileSystem(other, uri) || isOwn(other)) continue;
    const text = await files.read(other);
    // (a name written with an escape is not seen in the text)
    if (text === null || !(text.includes(`"${exported}"`) || text.includes('\\'))) continue;
    if (importedIn(text).some((spec) => isOwn(uriFor(resolveModulePath(spec, path), other)))) found.push(other);
  }
  return found;
}

// Where a name files share is written: where it is declared, its uses
// there, and in each file that imports it the import and its uses
export async function referencesTo(files: Files, { uri, exported }: SharedName, includeDeclaration: boolean): Promise<{ uri: string; text: string; places: { at: number; length: number }[] }[]> {
  const found: { uri: string; text: string; places: { at: number; length: number }[] }[] = [];
  for (const file of [uri, ...(await importersOf(files, uri, exported))]) {
    const text = await files.read(file);
    if (text === null) continue;
    const places = new Map<number, number>();
    for (const s of await files.shared(file)) {
      if (s.exported !== exported || fileOf(s.uri) !== fileOf(uri)) continue;
      if (file !== uri || includeDeclaration) places.set(s.at, s.name.length);
      for (const at of s.uses) places.set(at, s.name.length);
    }
    found.push({ uri: file, text, places: [...places].sort(([a], [b]) => a - b).map(([at, length]) => ({ at, length })) });
  }
  return found;
}

// The files that import a name and call it what the file that exports it
// does, each with where its import names it: a rename there renames it here.
// (One that gives it another name keeps that.)
export async function sameNameIn(files: Files, { uri, exported, name }: SharedName): Promise<{ uri: string; text: string; at: number }[]> {
  const found: { uri: string; text: string; at: number }[] = [];
  for (const other of await importersOf(files, uri, exported)) {
    const text = await files.read(other);
    const same = (await files.shared(other)).find((s) => s.exported === exported && s.name === name && fileOf(s.uri) === fileOf(uri));
    if (text !== null && same) found.push({ uri: other, text, at: same.at });
  }
  return found;
}
