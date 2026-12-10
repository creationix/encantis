// =============================================================================
// Inlay hints: what the compiler inferred, written into the line
//
// - after each name bound with no type written, its type, as the checker
//   solved it (`let w: i32 = p.x * k`): a `let`'s, by position or by field
//   (`let (t: u8, s: u16) = pair`, after the colon of a part by its field's
//   name), a `for`'s, an `if let`'s and `elif let`'s, and an untyped
//   `global`'s and `data`'s
// - before an argument that is a literal, the name of its parameter
//   (`shift(origin, by: 3)`), as the checker resolved the call: a generic's
//   to its instance, a method call's to the call it is (x.f(a) is f(x, a))
// =============================================================================

import { type CallExpr, type Expr, type LetPattern, type Module, partBinding, type Pattern } from '@encantis/compiler/ast';
import { isRefusedType, namedPartAt, type TypeCheckResult } from '@encantis/compiler/checker';
import { bindingTypeAt } from '@encantis/compiler/instances';
import { brandOf, canonicalKey, isOptional, named, type ResolvedType, typeToString, unwrap, unwrapOptional } from '@encantis/compiler/types';
import { formatLine } from '@encantis/compiler/formatter';
import type { MetaOutput } from '@encantis/compiler/meta';
import { type InlayHint, InlayHintKind, type Position } from 'vscode-languageserver/lib/common/api';
import { codeAfter, nameAfter } from './scan';

// A type longer than this is cut, as an editor line has little room.
const LONGEST = 48;

export interface HintSource {
  text: string;
  module: Module;
  check: TypeCheckResult;
  meta: MetaOutput;
}

// The hints for the part of the text from `from` to `to` (offsets), where
// `answers` says the analysis is of the text as it is there.
export function inlayHints(source: HintSource, from: number, to: number, positionAt: (offset: number) => Position, answers: (offset: number) => boolean): InlayHint[] {
  const { text, check, meta } = source;
  const hints: InlayHint[] = [];
  const written = namer(check);
  const within = (offset: number) => offset >= from && offset <= to && answers(offset);

  // The type of the name bound at an offset: as the checker resolved it,
  // which keeps the names of types (Vec(Cell)), or else as the meta has it
  const typeAt = (offset: number): string | null => {
    const resolved = check.brandedBindings.get(offset) ?? bindingTypeAt(check, offset);
    // A refused value has no type to show.
    if (isRefusedType(resolved)) return null;
    let shown: string | null = resolved ? written(resolved) : null;
    if (!shown) {
      const at = positionAt(offset);
      const hint = meta.hints[`${at.line}:${at.character}`];
      const type = hint && meta.types[hint.type]?.type;
      shown = type ? formatLine(type) : null;
    }
    return shown;
  };

  // `short`: a part by its field's name, `x:`, whose type is shown after
  // its colon (`x: u8`)
  const typeHint = (name: string, at: number, short = false) => {
    if (at < 0 || name === '_' || !within(at)) return;
    const type = typeAt(at);
    if (!type) return;
    // (one too long is cut, and shown whole where the editor shows more)
    const cut = type.length > LONGEST ? `${type.slice(0, LONGEST - 1)}…` : type;
    const whole = cut === type ? {} : { tooltip: type };
    const after = short ? codeAfter(text, at + name.length) : -1;
    const colon = text[after] === ':' ? after : -1;
    if (colon >= 0) hints.push({ position: positionAt(colon + 1), label: cut, kind: InlayHintKind.Type, paddingLeft: true, ...whole });
    else hints.push({ position: positionAt(at + name.length), label: `: ${cut}`, kind: InlayHintKind.Type, ...whole });
  };

  // The names a pattern binds, as each is written
  const bound = (pattern: Pattern): void => {
    if (pattern.kind === 'IdentPattern') typeHint(pattern.name, pattern.span.start);
    else if (pattern.kind === 'TuplePattern') {
      for (const element of pattern.elements) {
        if (element.kind === 'positional') bound(element.pattern);
        else typeHint(element.binding ?? element.field, namedPartAt(element), element.binding === null);
      }
    }
  };

  // The names an `if let`'s or `elif let`'s pattern binds
  const boundByLet = (pattern: LetPattern | null): void => {
    if (pattern?.kind === 'binding') typeHint(pattern.name, pattern.span.start);
    else if (pattern?.kind === 'constructor') {
      for (const part of pattern.elements) {
        const binding = partBinding(part);
        if (binding) typeHint(binding.name, binding.at, part.kind === 'namedShort');
      }
    }
  };

  const parameterHints = (call: CallExpr): void => {
    // The call as the checker resolved it, and the function it calls
    const resolved = check.calls.get(call);
    const as = resolved?.kind === 'CallExpr' ? resolved : call;
    if (as.callee.kind !== 'IdentExpr') return;
    const symbol = check.symbols.get(as.callee.name);
    if (symbol?.kind !== 'func') return;
    as.args.forEach((arg, i) => {
      const param = symbol.type.params[i]?.name;
      // Only a written argument of the call, a literal, given by position
      if (!param || arg.name !== null || !arg.value || !call.args.includes(arg) || !literal(text, arg.value)) return;
      if (!within(arg.span.start)) return;
      hints.push({ position: positionAt(arg.span.start), label: `${param}:`, kind: InlayHintKind.Parameter, paddingRight: true });
    });
  };

  const visit = (node: unknown): void => {
    if (!node || typeof node !== 'object') return;
    if (Array.isArray(node)) {
      for (const each of node) visit(each);
      return;
    }
    const n = node as { kind?: string; span?: { start: number; end: number } };
    // Nothing of it is in the part asked for
    if (n.span && (n.span.end < from || n.span.start > to)) return;
    if (n.kind === 'LetStmt' || n.kind === 'GlobalDecl') {
      const stmt = node as { pattern: Pattern; type: unknown };
      if (stmt.type === null) bound(stmt.pattern);
    } else if (n.kind === 'DataDecl') {
      const data = node as { ident: string; type?: unknown; span: { start: number } };
      if (!data.type) typeHint(data.ident, nameAfter(text, data.ident, data.span.start));
    } else if (n.kind === 'IfExpr' || n.kind === 'ElifBranch') {
      boundByLet((node as { pattern: LetPattern | null }).pattern);
    } else if (n.kind === 'ForBinding') {
      const binding = node as { value: string; index: string | null; span: { start: number } };
      for (const name of [binding.index, binding.value]) {
        if (name) typeHint(name, nameAfter(text, name, binding.span.start));
      }
    } else if (n.kind === 'CallExpr') {
      parameterHints(node as CallExpr);
    }
    for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value);
  };
  visit(source.module.decls);
  return hints.sort((a, b) => a.position.line - b.position.line || a.position.character - b.position.character);
}

// The type of the name bound at an offset as a hint shows it, by the names
// the module knows for it, where the checker recorded one there (not in a
// generic's body, whose names are of a type in each instance); hover shows
// a variable so
export function bindingShown(check: TypeCheckResult, offset: number): string | null {
  const resolved = check.brandedBindings.get(offset) ?? bindingTypeAt(check, offset);
  return resolved && !isRefusedType(resolved) ? namer(check)(resolved) : null;
}

// How a type is written by the names the module knows for it. A binding's
// type is resolved to its structure; a struct or an enum the module names (a
// type it declares, a generic type applied: Vec(Cell)) is written by that
// name, also behind a pointer, in a slice, an array or a field: by the one
// name that fits it, or by its own or the first of several that are one
// type. (An application given functions, Set(K, hash, eq), is a type of
// its own: it names only a binding the checker says is of it, through
// brandedBindings.) An alias of anything else
// (type Index = u32) is not used for it, and no name of another module is
// (one there may be another type here): a struct or an enum this module has
// no name for is written out.
function namer(check: TypeCheckResult): (type: ResolvedType) => string {
  const names = new Map<string, Set<string>>();
  // (the names of types given functions, or holding one that is: a plain
  // struct of their fields is none of them)
  const branded = new Set<string>();
  const aliases: [string, ResolvedType][] = [];
  const add = (name: string, type: ResolvedType) => {
    if (holdsBrand(type)) branded.add(name);
    const shape = unwrap(type);
    if (shape.kind !== 'tuple' && shape.kind !== 'enum') return;
    const key = typeToString(structure(shape));
    names.set(key, (names.get(key) ?? new Set()).add(name));
  };
  for (const [name, symbol] of check.symbols) {
    if (symbol.kind !== 'type') continue;
    // (the type as declared, with the functions its applications are given)
    const declared = check.brandedTypes.get(name);
    add(name, declared ?? symbol.type);
    if (declared) aliases.push([name, declared]);
  }
  for (const [name, applied] of check.appliedHere) add(name, applied);
  // A name whose types are all names of this module (Vec(Cell), not Vec(Pt)
  // of the module that declares Vec)
  // (a name is a word of its own: no field's name, myField, has one in it)
  const known = (name: string) => (name.match(/\b[A-Z][A-Za-z0-9_]*/g) ?? []).every((part) => check.symbols.has(part));
  // The type with each part that a name of the module fits under that name:
  // the part itself, or what a pointer, a slice, an array or a field holds
  const local = (type: ResolvedType, seen: Set<ResolvedType>): ResolvedType => {
    // A type given functions, or holding one, as the checker kept it for a
    // binding: by a name of this module that is that type (type Hashed =
    // Box(u32, hash)), or else by its own, the application as written
    // (Box(u32, hash)); never by a name only its fields fit
    // (Box(u32, hash), *Box(u32, hash), (inner: Box(u32, hash)): no plain
    // struct of its fields is it)
    const brand = holdsBrand(type);
    if (brand) {
      // (the same type with each function where it is: a key of it, as
      // typeEquals takes a plain struct for any application of its fields)
      const key = canonicalKey(type);
      const alias = aliases.find(([, t]) => canonicalKey(t) === key);
      if (alias) return named(alias[0], unwrap(type));
      // (or an optional of one: ?P for a ?Ptr(u32, hash))
      const some = isOptional(type) ? canonicalKey(unwrapOptional(type)) : null;
      const of = some && aliases.find(([, t]) => canonicalKey(t) === some);
      if (of) return named(`?${of[0]}`, unwrap(type));
      if (type.kind === 'named' && known(type.name) && (type.brand || check.symbols.get(type.name)?.kind === 'type')) return type;
    }
    const shape = unwrap(type);
    const candidates = brand ? [] : [...(names.get(typeToString(structure(shape))) ?? [])].filter((c) => known(c) && !branded.has(c));
    const own = type.kind === 'named' && candidates.includes(type.name) ? type.name : candidates[0];
    if (own) return named(own, shape);
    if (seen.has(shape)) return type;
    seen.add(shape);
    switch (shape.kind) {
      case 'pointer':
        return { ...shape, pointee: local(shape.pointee, seen) };
      case 'slice':
      case 'array':
        return { ...shape, element: local(shape.element, seen) };
      case 'tuple':
        return { ...shape, fields: shape.fields.map((f) => ({ ...f, type: local(f.type, seen) })) };
      case 'func':
        return {
          ...shape,
          params: shape.params.map((f) => ({ ...f, type: local(f.type, seen) })),
          returns: shape.returns.map((f) => ({ ...f, type: local(f.type, seen) })),
        };
      default:
        return structure(type);
    }
  };
  return (type: ResolvedType): string => {
    const written = typeToString(local(type, new Set()));
    return asWritten(known(written) ? written : typeToString(structure(type)));
  };
}

// A type as it is written in a program: a function type is `(i32) -> i32`
// and `(i32) -> ()`, where messages say `func(i32) -> i32` and `func(i32)`
function asWritten(shown: string): string {
  let out = '';
  for (let i = 0; i < shown.length; ) {
    const at = shown.indexOf('func(', i);
    if (at < 0 || /[A-Za-z0-9_]/.test(shown[at - 1] ?? ' ')) {
      if (at < 0) return out + shown.slice(i);
      out += shown.slice(i, at + 5);
      i = at + 5;
      continue;
    }
    let depth = 0;
    let end = at + 4;
    for (; end < shown.length; end++) {
      if (shown[end] === '(') depth++;
      else if (shown[end] === ')' && --depth === 0) break;
    }
    const params = asWritten(shown.slice(at + 4, end + 1));
    out += shown.slice(i, at) + params + (shown.startsWith(' -> ', end + 1) ? '' : ' -> ()');
    i = end + 1;
  }
  return out;
}

// Whether a type is or holds an application of a generic type given
// functions, behind a pointer, in a slice, an array, a field or a function's
// parameter or result
function holdsBrand(type: ResolvedType, seen = new Set<ResolvedType>()): boolean {
  if (seen.has(type)) return false;
  seen.add(type);
  if (brandOf(type)) return true;
  const u = unwrap(type);
  if (u.kind === 'pointer') return holdsBrand(u.pointee, seen);
  if (u.kind === 'slice' || u.kind === 'array') return holdsBrand(u.element, seen);
  if (u.kind === 'func') return [...u.params, ...u.returns].some((f) => holdsBrand(f.type, seen));
  return u.kind === 'tuple' && u.fields.some((f) => holdsBrand(f.type, seen));
}

// A type with no names left in it, at any depth: what two types that are
// the same are written as alike. A type that refers to itself (type Node =
// (next: ?*Node)) keeps the reference, which is written by its name.
function structure(type: ResolvedType, seen = new Set<ResolvedType>()): ResolvedType {
  let t = type;
  while (t.kind === 'named') t = t.type;
  if (seen.has(t)) return t;
  seen.add(t);
  switch (t.kind) {
    case 'pointer':
      return { ...t, pointee: structure(t.pointee, seen) };
    case 'slice':
    case 'array':
      return { ...t, element: structure(t.element, seen) };
    case 'tuple':
      return { ...t, fields: t.fields.map((f) => ({ ...f, type: structure(f.type, seen) })) };
    case 'enum':
      return { ...t, name: undefined, variants: t.variants.map((v) => ({ ...v, fields: v.fields?.map((f) => ({ ...f, type: structure(f.type, seen) })) ?? null })) };
    case 'func':
      return {
        ...t,
        params: t.params.map((f) => ({ ...f, type: structure(f.type, seen) })),
        returns: t.returns.map((f) => ({ ...f, type: structure(f.type, seen) })),
      };
    default:
      return t;
  }
}

// A literal as written, or a negated one: what a parameter's name says the
// meaning of. (A def is a literal to the checker, but its name says enough.)
function literal(text: string, expr: Expr): boolean {
  const written = text.slice(expr.span.start, expr.span.end);
  return /^(?:-?\s*[0-9]|["'`]|x"|b"|true$|false$)/.test(written);
}
