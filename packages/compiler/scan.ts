// =============================================================================
// What a place in the text is in: code, a comment, or a literal
// =============================================================================

// A comment, or a string or a literal in single quotes ('a', 'ok') from quote
// to quote. `open` where the text ends before it does.
export interface Piece {
  kind: 'comment' | 'quoted';
  start: number;
  end: number;
  open: boolean;
}

// The pieces of the text, read from its start past comments and escapes, in
// order, up to the one that `until` is in or on. Each can go on over lines,
// and only from the start of the text is it known whether a line starts in
// one, unless `from` is known to be in code.
export function* pieces(text: string, until: number, from = 0): Generator<Piece> {
  let i = from;
  while (i < text.length && i <= until) {
    const ch = text[i];
    if (ch === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) {
      // A line comment ends at its line's end, which is no part of it.
      const line = text[i + 1] === '/';
      const at = text.indexOf(line ? '\n' : '*/', i + 2);
      const end = at === -1 ? text.length : line ? at : at + 2;
      yield { kind: 'comment', start: i, end, open: at === -1 && !line };
      i = end;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const start = i;
      i++;
      while (i < text.length && text[i] !== ch) i += text[i] === '\\' ? 2 : 1;
      const end = Math.min(i + 1, text.length);
      yield { kind: 'quoted', start, end, open: i >= text.length };
      i = end;
      continue;
    }
    i++;
  }
}

// The piece that `offset` is in or on, or null in code. The end of the text
// is in a piece that is open there.
export function pieceAt(text: string, offset: number): Piece | null {
  for (const piece of pieces(text, offset)) {
    if (offset >= piece.start && (offset < piece.end || (piece.open && offset === piece.end))) return piece;
  }
  return null;
}

// The literal that `offset` is in or on (a string, one in single quotes), as
// a word: null in code and in a comment.
export function literalAt(text: string, offset: number): { word: string; start: number; end: number } | null {
  const piece = pieceAt(text, offset);
  if (!piece || piece.kind === 'comment' || offset >= piece.end) return null;
  return { word: text.slice(piece.start, piece.end), start: piece.start, end: piece.end };
}

// Whether text[at, at + length) is a whole name, not a part of a longer one.
export function wholeName(text: string, at: number, length: number): boolean {
  return !/[A-Za-z0-9_]/.test(text[at - 1] ?? ' ') && !/[A-Za-z0-9_]/.test(text[at + length] ?? ' ');
}

// Where a name is first written as a whole name in a text, from an offset on:
// not as a part of a longer name (see wholeName), or -1.
// `from` is in code, as a declaration's start is, and a name in a comment or
// in a string after it is passed over.
// (each candidate is looked at with the text up to it read from where code
// is known to be: no further, so a name found ends the reading)
export function nameAfter(text: string, name: string, from: number): number {
  let code = from;
  for (let at = text.indexOf(name, from); at !== -1; at = text.indexOf(name, Math.max(at + 1, code))) {
    let inside: Piece | undefined;
    for (const piece of pieces(text, at, code)) {
      if (piece.end > at) inside = piece;
      else code = piece.end;
    }
    if (inside) code = inside.end;
    else if (wholeName(text, at, name.length)) return at;
    else code = at;
  }
  return -1;
}

// Where the next character that is not a space or in a comment is, from an
// offset in code: the colon after a short part `x /* c */ :`
export function codeAfter(text: string, from: number): number {
  const between = /(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*/y;
  between.lastIndex = from;
  between.exec(text);
  return between.lastIndex;
}
