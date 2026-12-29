// =============================================================================
// The names files share: what a module exports, and what it imports from other
// source files, each with its uses in the module. The references and the
// renames that go from one file to another are found by them.
// =============================================================================

import { type ExportDecl, exportedNames, importedAlone, importedLocal, type Module } from '@encantis/compiler/ast';
import { foreignVariantAt, INSTANCE_STRIDE, type ProgramCheckResult, type TypeCheckResult, typecheck } from '@encantis/compiler/checker';
import { getSourceImports, isSourceImport, resolveModulePath } from '@encantis/compiler/loader';
import { parse } from '@encantis/compiler/parser';
import { fieldLocations, findReferences, type RenameLocation } from '@encantis/compiler/queries';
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
  // A type is exported by its own name, and so are an enum's variants, which a
  // rename where it is declared renames in every import of it too
  byOwnName?: true;
  // A variant: a pattern on a value of its enum names it with no import
  variant?: true;
  // Such patterns of a module that has no name for the variant, all of them
  // in `uses`: nothing declares it here
  patterns?: true;
}

// Where a module's export of a name declares its name: the offset and the
// name, or the export's start for one with no name of its own (a memory).
export function exportedAt(module: Module, text: string, name: string): { offset: number; length: number } | null {
  const type = module.decls.flatMap(exportedNames).find((n) => n.name === name);
  if (type) return { offset: type.at, length: name.length };
  const decl = module.decls.find((d): d is ExportDecl => d.kind === 'ExportDecl' && d.name === name);
  if (!decl) return null;
  const item = decl.item;
  const ident =
    item.kind === 'FuncDecl' || item.kind === 'TypeFuncDecl' || item.kind === 'DefDecl'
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
  for (const decl of module.decls) {
    if (check.leftOut.has(decl) || (decl.kind !== 'TypeDecl' && decl.kind !== 'EnumDecl')) continue;
    // (a variant is named by other modules' patterns, its enum exported or not)
    for (const { name, at, node } of exportedNames(decl.kind === 'EnumDecl' ? { ...decl, exported: true } : decl)) {
      if (check.leftOut.has(node) || (node.kind !== 'EnumVariant' && !decl.exported)) continue;
      shared.push({ uri, exported: name, name, at, uses: usesOf(at), ...(decl.exported ? { byOwnName: true } : {}), ...(node.kind === 'EnumVariant' ? { variant: true } : {}) });
    }
  }
  for (const decl of getSourceImports(module, true)) {
    const from = uriOf(decl.module);
    if (from === null) continue;
    for (const each of decl.items) {
      const { name: exported, item, span } = each;
      const quoted = span.start;
      // (an import with no name here is at the name it is exported by)
      const local = importedLocal(item);
      const name = local ?? /^"[^"]*"/.exec(text.slice(quoted, quoted + 300))?.[0] ?? '';
      const at = importedAlone(each) ? item.span.start : item.kind === 'TypeDecl' ? item.ident.span.start : local ? nameAfter(text, local, item.span.start) : quoted;
      shared.push({ uri: from, exported, name, at, uses: local ? usesOf(at) : [], quoted, ...(item.kind === 'ImportVariant' ? { variant: true } : {}) });
    }
  }
  // The patterns that name a variant this module has no name for
  const foreign = new Map<string, SharedName>();
  for (const start of new Set([...check.patternEnums.keys()].map((at) => at % INSTANCE_STRIDE))) {
    const variant = foreignVariantAt(check, start)?.variant;
    // (a module with no path is checked with no other)
    if (!variant?.at?.file || text.slice(start, start + variant.name.length) !== variant.name) continue;
    const from = uriFor(variant.at.file, uri);
    if (fileOf(from) === fileOf(uri)) continue;
    const key = `${fileOf(from)}:${variant.name}`;
    const same = foreign.get(key);
    if (same) same.uses.push(start);
    else foreign.set(key, { uri: from, exported: variant.name, name: variant.name, at: start, uses: [start], variant: true, patterns: true });
  }
  return [...shared, ...foreign.values()];
}

// Whether two are one name. Something else can be exported by the name of a
// variant whose enum is not (`export "Dot" func ...` beside `enum E { Dot }`);
// nothing else can by an exported one's.
function sameShared(s: SharedName, shared: SharedName): boolean {
  if (s.exported !== shared.exported || fileOf(s.uri) !== fileOf(shared.uri)) return false;
  return shared.byOwnName === true || !!s.variant === !!shared.variant;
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
  if (!module) return null;
  const check = typecheck(module, { source: recovered?.text ?? text });
  return { module: check.module, check };
}

// Whether a module imports names alone: what each is (a function, a def, a
// global) is known only in its program, not of the module on its own
export function importsAlone(module: Module): boolean {
  return getSourceImports(module, true).some((decl) => decl.items.some(importedAlone));
}

// The files a name is looked for in, by their URIs: the language server's
// are the workspace's, an open one as the editor has it, and the commands'
// are a folder's (disk.ts)
export interface Files {
  list(): Promise<string[]>;
  read(uri: string): Promise<string | null>;
  shared(uri: string): Promise<SharedName[]>;
  // What names fields in each file of the program of a file, or null where
  // the program does not load
  fields(uri: string): Promise<FileFields[] | null>;
}

// A file of a program, by the path the program has for it, and what the
// program's check knows of the fields it names
export interface FileFields extends Pick<TypeCheckResult, 'fieldNames' | 'references' | 'sameFields'> {
  path: string;
  text: string;
}
export function fieldsOf(program: ProgramCheckResult, sources: ReadonlyMap<string, string>): FileFields[] {
  return [...program.results].map(([path, { fieldNames, references, sameFields }]) => ({ path, text: sources.get(path) ?? '', fieldNames, references, sameFields }));
}

// The files that import a file and what it exports by a name, or may. A
// variant is named by the patterns of any file that imports it through others.
export async function importersOf(files: Files, uri: string, { exported, variant }: Pick<SharedName, 'exported' | 'variant'>): Promise<string[]> {
  const own = fileOf(uri);
  const isOwn = (other: string) => other === uri || fileOf(other) === own;
  const found: string[] = [];
  const reachedFrom = variant && reaches(files);
  const written = new RegExp(`(?<![A-Za-z0-9_])${variant ? exported : ''}(?![A-Za-z0-9_])`);
  for (const other of await files.list()) {
    const path = pathFor(other);
    if (path === null || !sameFileSystem(other, uri) || isOwn(other)) continue;
    const text = await files.read(other);
    if (reachedFrom) {
      if (text !== null && written.test(text) && (await reachedFrom(other)).has(own)) found.push(other);
      continue;
    }
    // (a name written with an escape is not seen in the text)
    if (text === null || !(text.includes(`"${exported}"`) || text.includes('\\'))) continue;
    if (importedIn(text).some((spec) => isOwn(uriFor(resolveModulePath(spec, path), other)))) found.push(other);
  }
  return found;
}

// The files each file imports, itself and through others among them
function reaches(files: Files): (uri: string) => Promise<Set<string>> {
  const imports = new Map<string, Promise<string[]>>();
  const importsOf = (uri: string): Promise<string[]> => {
    let found = imports.get(uri);
    if (!found) {
      const path = pathFor(uri);
      found = path === null ? Promise.resolve([]) : files.read(uri).then((text) => importedIn(text ?? '').map((spec) => uriFor(resolveModulePath(spec, path), uri)));
      imports.set(uri, found);
    }
    return found;
  };
  const reached = new Map<string, Promise<Set<string>>>();
  return (uri) => {
    let found = reached.get(uri);
    if (!found) {
      found = (async () => {
        const all = new Set([uri]);
        for (const from of all) for (const to of await importsOf(from)) all.add(to);
        return new Set([...all].map(fileOf));
      })();
      reached.set(uri, found);
    }
    return found;
  };
}

// Where a name files share is written: where it is declared, its uses
// there, and in each file that imports it the import and its uses
export async function referencesTo(files: Files, shared: SharedName, includeDeclaration: boolean): Promise<{ uri: string; text: string; places: { at: number; length: number }[] }[]> {
  const found: { uri: string; text: string; places: { at: number; length: number }[] }[] = [];
  const { uri } = shared;
  for (const file of [uri, ...(await importersOf(files, uri, shared))]) {
    const text = await files.read(file);
    if (text === null) continue;
    const places = new Map<number, number>();
    for (const s of await files.shared(file)) {
      if (!sameShared(s, shared)) continue;
      if (file !== uri || includeDeclaration) places.set(s.at, s.name.length);
      for (const at of s.uses) places.set(at, s.name.length);
    }
    found.push({ uri: file, text, places: [...places].sort(([a], [b]) => a - b).map(([at, length]) => ({ at, length })) });
  }
  return found;
}

// An import that writes the declaration of what it names
const IMPORT_DECLARED = /(?<!\bexport\s+"[^"\n]*)"\s*(?:type|func|global)\b/;

// A field's places in each file that names it, each as rename gives it, and
// where the file declares it. A field is named by a file whose program holds
// the file that declares it, also where it imports that file through others,
// and no import names it: the file's program says which fields it names (see
// TypeCheckResult.fieldNames). A file that writes another's struct again,
// in an import, declares its fields too: the import ties the two
// (sameFields), and the files of both are looked in. One
// check of a program answers for every file in it: they are checked from the
// one that imports the most, and only where the field's name is written, or
// an import's declaration, which can tie two structs that other files
// declare, and the imports lead to a file that declares it. `unchecked`: the files of those
// whose program does not load.
export interface FieldFound {
  uri: string;
  text: string;
  places: RenameLocation[];
  declared: number[];
}
export async function fieldsTo(files: Files, declared: readonly { uri: string; offset: number }[], name: string): Promise<{ found: FieldFound[]; unchecked: string[] }> {
  const listed = await files.list();
  const uris = new Map<string, string>();
  for (const uri of [...declared.map((d) => d.uri), ...listed]) if (!uris.has(fileOf(uri))) uris.set(fileOf(uri), uri);
  // Where each file declares it
  const declaring = new Map<string, Set<number>>();
  const declare = (file: string, offset: number) => {
    const at = declaring.get(file) ?? new Set();
    if (at.has(offset)) return false;
    declaring.set(file, at.add(offset));
    return true;
  };
  for (const { uri, offset } of declared) declare(fileOf(uri), offset);
  const reachedFrom = reaches(files);
  const written = new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`);
  const looked = (text: string) => written.test(text) || IMPORT_DECLARED.test(text);
  // What each program said of each file it holds that is looked in
  const known = new Map<string, { tables: FileFields[]; files: Map<string, string> }[]>();
  const unchecked = new Map<string, boolean>(); // whether it writes the name
  for (let more = true; more; ) {
    more = false;
    const asked: { uri: string; file: string; size: number }[] = [];
    for (const [file, uri] of uris) {
      if (known.has(file) || unchecked.has(file) || !looked((await files.read(uri)) ?? '')) continue;
      const reach = await reachedFrom(uri);
      if ([...reach].some((f) => declaring.has(f))) asked.push({ uri, file, size: reach.size });
    }
    for (const { uri, file } of asked.sort((a, b) => b.size - a.size)) {
      if (known.has(file)) continue;
      const program = await files.fields(uri);
      if (!program) {
        unchecked.set(file, written.test((await files.read(uri)) ?? ''));
        continue;
      }
      const fileAt = new Map(program.map((m) => [m.path, fileOf(uriFor(m.path, uri))]));
      for (const tables of program) {
        const own = fileAt.get(tables.path) as string;
        if (!looked(tables.text)) continue;
        if (!uris.has(own)) uris.set(own, uriFor(tables.path, uri));
        known.set(own, [...(known.get(own) ?? []), { tables: [tables], files: fileAt }]);
      }
      more = true;
    }
    // A field one file declares again is the other's too
    for (let grown = true; grown; ) {
      grown = false;
      for (const [own, checks] of known) {
        for (const { tables, files: fileAt } of checks) {
          for (const { sameFields } of tables) {
            for (const places of sameFields) {
              const tied = places.map((t) => ({ file: t.file === null ? own : fileAt.get(t.file) ?? fileOf(uriFor(t.file, uris.get(own) as string)), offset: t.offset }));
              if (!tied.some((t) => declaring.get(t.file)?.has(t.offset))) continue;
              for (const t of tied) if (declare(t.file, t.offset)) grown = more = true;
            }
          }
        }
      }
    }
  }
  const found: FieldFound[] = [];
  for (const [file, uri] of uris) {
    const checks = known.get(file);
    if (!checks) continue;
    const places = new Map<number, RenameLocation>();
    for (const { tables, files: fileAt } of checks) {
      for (const t of tables) {
        const at = [...fileAt].flatMap(([path, f]) => [...(declaring.get(f) ?? [])].map((offset) => ({ file: f === file ? null : path, offset })));
        for (const l of fieldLocations(t, at, name.length)) places.set(l.offset, l);
      }
    }
    if (places.size > 0) found.push({ uri, text: checks[0].tables[0].text, places: [...places.values()].sort((a, b) => a.offset - b.offset), declared: [...(declaring.get(file) ?? [])].sort((a, b) => a - b) });
  }
  return { found, unchecked: [...unchecked].flatMap(([file, writes]) => (writes ? [uris.get(file) as string] : [])) };
}

// The files that import a name and call it what the file that exports it
// does, each with where its import names it: a rename there renames it here.
// (One that gives it another name keeps that.)
export async function sameNameIn(files: Files, shared: SharedName): Promise<{ uri: string; text: string; at: number }[]> {
  const { uri, name } = shared;
  const found: { uri: string; text: string; at: number }[] = [];
  for (const other of await importersOf(files, uri, shared)) {
    const text = await files.read(other);
    const same = (await files.shared(other)).find((s) => s.name === name && !s.patterns && sameShared(s, shared));
    if (text !== null && same) found.push({ uri: other, text, at: same.at });
  }
  return found;
}

// Where other files write the name a type or a variant has where it is
// declared, which a rename there renames here: in the
// quotes of each import of it, also one that gives it another name, and in
// the patterns that name a variant with no import
export async function exportedNameIn(files: Files, shared: SharedName): Promise<{ uri: string; text: string; at: number[] }[]> {
  if (!shared.byOwnName && !shared.variant) return [];
  const found: { uri: string; text: string; at: number[] }[] = [];
  for (const other of await importersOf(files, shared.uri, shared)) {
    const text = await files.read(other);
    if (text === null) continue;
    const at = (await files.shared(other)).flatMap((s) => (!sameShared(s, shared) ? [] : s.patterns ? s.uses : s.quoted !== undefined ? [s.quoted + 1] : []));
    if (at.length > 0) found.push({ uri: other, text, at: at.sort((a, b) => a - b) });
  }
  return found;
}
