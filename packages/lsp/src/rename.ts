// =============================================================================
// Rename: the places a name is renamed at, and whether a new name will do
// =============================================================================

import type { Module } from '@encantis/compiler/ast';
import { BUILTIN_NAMES, type TypeCheckResult } from '@encantis/compiler/checker';
import { rename, type RenameLocation } from '@encantis/compiler/queries';
import { PRIMITIVE_NAMES } from '@encantis/compiler/types';
import { nameAfter } from './scan';
import { KEYWORDS } from './words';


export interface RenamePlan {
  name: string;
  // Where the name is written, each place renamed, in order
  places: number[];
  // Of those, the places where the name is a field's: a shorthand there,
  // `x:`, keeps the variable it stands for (`px: x`)
  fields: number[];
  both: number[];
  // Where an export takes its name from its function or global (`export
  // func add`): there the name it is exported by is written, so that the
  // module's exports stay as they are (`export "add" func plus`).
  exports: number[];
  // Where the name is a field's, where it is declared, in this module (`file`
  // null) or another: other modules may name it too
  declared: { file: string | null; offset: number }[] | null;
  // Whether it is imported by its name alone, one of the places in its quotes
  alone?: true | 'enum';
}

export type Planned = RenamePlan | { refused: string } | null;

// What renaming the name at an offset renames, or why it cannot be renamed,
// or null where no name of the module's is written there (a builtin, a
// keyword)
export function planRename(text: string, module: Module, check: TypeCheckResult, offset: number): Planned {
  const found = rename(text, module, check, offset);
  // A declaration that is defined where it starts (a data of a test) starts
  // with a keyword, which is no name of its.
  // (a label may be a word that starts a statement elsewhere: assert, test)
  if (!found || (KEYWORDS.has(found.oldName) && !found.label)) return null;
  if (found.refused) return { refused: found.refused };
  if (found.locations.length === 0) return null;
  const places = found.locations.map((l) => l.offset).sort((a, b) => a - b);
  const fields = found.locations.filter((l) => l.field).map((l) => l.offset);
  const both = found.locations.filter((l) => l.both).map((l) => l.offset);
  const exports: number[] = [];
  for (const decl of module.decls) {
    if (decl.kind !== 'ExportDecl') continue;
    const item = decl.item;
    // The name is the export's own where no string is written before the item.
    if (text.slice(decl.span.start, item.span.start).includes('"')) continue;
    const own =
      item.kind === 'FuncDecl' || item.kind === 'TypeFuncDecl' || item.kind === 'DefDecl'
        ? item.ident
        : item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern'
          ? item.pattern.name
          : null;
    if (own === found.oldName && places.includes(nameAfter(text, own, item.span.start))) exports.push(item.span.start);
  }
  return { name: found.oldName, places, fields, both, exports, declared: found.declared ?? null, ...(found.alone ? { alone: found.alone } : {}) };
}

// The same of a field in another file of its program, at these places
export function planOfField(name: string, locations: RenameLocation[]): RenamePlan {
  const at = (only: (l: RenameLocation) => boolean | undefined) => locations.filter(only).map((l) => l.offset);
  return { name, places: at(() => true), fields: at((l) => l.field), both: at((l) => l.both), exports: [], declared: null };
}

// Why a name cannot take the place of another, or null where it can: a value
// is named with a lower case letter first and a type with an upper case one,
// and neither is a word of the language or a builtin.
export function refusedName(old: string, name: string): string | null {
  const type = /^[A-Z]/.test(old);
  const pattern = type ? /^[A-Z][A-Za-z0-9_]*$/ : /^[a-z][A-Za-z0-9_]*$/;
  if (!pattern.test(name) || name.endsWith('-')) {
    return type
      ? `'${name}' is not a type's name: it starts with an upper case letter, followed by letters, digits, _ and -`
      : `'${name}' is not a name: it starts with a lower case letter, followed by letters, digits, _ and -`;
  }
  if (KEYWORDS.has(name)) return `'${name}' is a keyword: choose another name`;
  if (PRIMITIVE_NAMES.has(name)) return `'${name}' is a type`;
  if (BUILTIN_NAMES.has(name)) return `'${name}' is a builtin`;
  return null;
}

// The text renamed, its edits (in order, by offsets of the text), and where
// the name is written in the renamed text. A shorthand, `count:` for a field
// and the variable of its name (`let (count:, clipped:) = f()`,
// `Point(x:, y:)`), is written out where one of them is renamed and the other
// keeps its name: the field, `let (count: total, clipped:)`, or the variable,
// `let (total: count, clipped:)`. Such an edit's `from` is where the
// shorthand starts: all it writes stands for the shorthand, the field and its
// value, which an error of either is said at.
// `quoted`: where a type's or a variant's name is written in the quotes of its
// imports, or a variant's in a pattern of a file that has no name for it,
// which is edited too and is no place of the name in this text, but for one
// of the plan's (an import of the name alone).
export function applyRename(text: string, plan: RenamePlan, name: string, quoted: number[] = []): { text: string; edits: { start: number; end: number; newText: string; from?: number }[]; places: number[] } {
  const fields = new Set(plan.fields);
  const renames = plan.places.map((start) => {
    const after = start + plan.name.length;
    const shorthand = /^:\s*(?=[,)])/.test(text.slice(after));
    if (!shorthand || plan.both.includes(start)) return { start, end: after, newText: name, place: 0 };
    return fields.has(start)
      ? { start, end: after + 1, newText: `${name}: ${plan.name}`, place: 0, from: start }
      : { start: after + 1, end: after + 1, newText: ` ${name}`, place: 1, from: start };
  });
  const imports = quoted.filter((start) => !plan.places.includes(start)).map((start) => ({ start, end: start + plan.name.length, newText: name, place: -1 }));
  const edits = [...renames, ...imports, ...plan.exports.map((start) => ({ start, end: start, newText: `"${plan.name}" `, place: -1 }))].sort(
    (a, b) => a.start - b.start || a.end - b.end,
  );
  let out = '';
  let at = 0;
  const places: number[] = [];
  for (const edit of edits) {
    out += text.slice(at, edit.start);
    if (edit.place >= 0) places.push(out.length + edit.place);
    out += edit.newText;
    at = edit.end;
  }
  out += text.slice(at);
  return { text: out, edits: edits.map(({ place: _, ...edit }) => edit), places };
}
