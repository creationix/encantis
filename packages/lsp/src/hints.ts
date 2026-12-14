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
import { namedPartAt, type TypeCheckResult } from '@encantis/compiler/checker';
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
  const within = (offset: number) => offset >= from && offset <= to && answers(offset);

  // The type of the name bound at an offset: as the checker writes it,
  // which keeps the names of types (Vec(Cell)), or else as the meta has it
  // (a refused value has no type to show)
  const typeAt = (offset: number): string | null => {
    const written = check.written(offset);
    if (written !== undefined) return written;
    const at = positionAt(offset);
    const hint = meta.hints[`${at.line}:${at.character}`];
    const type = hint && meta.types[hint.type]?.type;
    return type ? formatLine(type) : null;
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

// The type of the name bound at an offset as a hint shows it, where the
// checker recorded one there and its declaration writes none; hover shows a
// variable so. One with its type written is shown as written: let a: Index.
export function bindingShown(check: TypeCheckResult, module: Module, offset: number): string | null {
  return typeWritten(module, offset) ? null : (check.written(offset) ?? null);
}

// Whether the declaration that binds the name at an offset writes its type
function typeWritten(module: Module, offset: number): boolean {
  let written = false;
  const visit = (node: unknown): void => {
    if (!node || typeof node !== 'object') return;
    if (Array.isArray(node)) {
      for (const each of node) visit(each);
      return;
    }
    const n = node as { kind?: string; span?: { start: number; end: number }; type?: { span: { start: number } } | null };
    if (n.span && (offset < n.span.start || offset >= n.span.end)) return;
    // (the innermost: a let in the value of another is its own)
    if (n.kind === 'LetStmt' || n.kind === 'GlobalDecl' || n.kind === 'DataDecl') written = !!n.type && offset < n.type.span.start;
    for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value);
  };
  visit(module.decls);
  return written;
}

// A literal as written, or a negated one: what a parameter's name says the
// meaning of. (A def is a literal to the checker, but its name says enough.)
function literal(text: string, expr: Expr): boolean {
  const written = text.slice(expr.span.start, expr.span.end);
  return /^(?:-?\s*[0-9]|["'`]|x"|b"|true$|false$)/.test(written);
}
