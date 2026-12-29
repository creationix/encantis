// Parser wrapper for Encantis
// Provides a clean API for parsing source code to AST

import type * as ohm from 'ohm-js'
import type { Module, Span } from './ast'
import { LiteralError, resetDefs } from './encantis-actions'
import { grammar, semantics } from './encantis-grammar'
import { pieceAt, pieces } from './scan'
import { type PrimitiveName, comptimeInt, literalFits, primitive, typeAssignable } from './types'
import { BUILTIN_NAMES } from './utils'

// Re-export all AST types for consumers
export * from './ast'

export interface ParseOptions {
  filePath?: string
  startRule?: string // Grammar rule to start parsing from (default: 'Module')
}

export interface ParseError {
  message: string
  shortMessage: string
  span: Span
  expected: string[]
}

export interface ParseResult {
  module: Module | null
  errors: ParseError[]
}

/**
 * Parse Encantis source code into an AST.
 *
 * @param source - The source code to parse
 * @param options - Optional configuration (filePath for error messages)
 * @returns ParseResult with module (if successful) and any errors
 */
export function parse(source: string, options: ParseOptions = {}): ParseResult {
  const { filePath, startRule } = options

  // Blank out shebang line to preserve byte offsets
  if (source.startsWith('#!')) {
    const newline = source.indexOf('\n')
    source = newline >= 0 ? ' '.repeat(newline) + source.slice(newline) : ' '.repeat(source.length)
  }

  // The parser nests a call for each level, and the stack it has is not
  // without end: deeper than the limit is an error before it is parsed.
  const deep = tooDeep(source)
  if (deep !== null) return { module: null, errors: [nestingError(source, deep)] }

  let matchResult: ohm.MatchResult
  try {
    matchResult = grammar.match(source, startRule)
  } catch (e) {
    if (e instanceof RangeError) return { module: null, errors: [nestingError(source, null)] }
    throw e
  }

  if (matchResult.failed()) {
    // Extract error information from Ohm's match result
    const error = extractError(matchResult, source, filePath)
    return {
      module: null,
      errors: [error],
    }
  }

  // Parse successful - convert to AST
  try {
    const module = semantics(matchResult).toAST() as Module
    return {
      module,
      errors: [],
    }
  } catch (e) {
    if (e instanceof RangeError) return { module: null, errors: [nestingError(source, null)] }
    // A literal the grammar accepts but the language does not (''), or a
    // form it reads only to say what to write instead.
    if (e instanceof LiteralError) {
      const before = source.slice(0, e.span.start)
      const line = before.split('\n').length
      const col = e.span.start - before.lastIndexOf('\n')
      return {
        module: null,
        errors: [{ message: `Line ${line}, col ${col}: ${e.message}`, shortMessage: e.message, span: e.span, expected: [] }],
      }
    }
    // Semantic action error (shouldn't happen with correct grammar)
    return {
      module: null,
      errors: [
        {
          message: `Internal parser error: ${e instanceof Error ? e.message : String(e)}`,
          shortMessage: 'Internal error',
          span: { start: 0, end: 0 },
          expected: [],
        },
      ],
    }
  } finally {
    // The next parse may start at Expr or another rule that never visits Module.
    resetDefs()
  }
}

// How deep brackets and prefixes may nest: ((( and [[[, and also *[]?*u8 or
// - - x, which parse as deep as brackets do though nothing closes them.
export const MAX_NESTING = 128

function nestingError(source: string, offset: number | null): ParseError {
  const at = offset ?? 0
  const before = source.slice(0, at)
  const line = before.split('\n').length
  const col = at - (before.lastIndexOf('\n') + 1) + 1
  const what = offset === null ? 'nested too deeply to parse' : `nested more than ${MAX_NESTING} deep`
  return {
    message: `Line ${line}, col ${col}: ${what}: brackets, and prefixes such as -, * and [], nest ${MAX_NESTING} deep at most`,
    shortMessage: what,
    span: { start: at, end: at + 1 },
    expected: [],
  }
}

// Where the source first nests more than MAX_NESTING deep, if it does.
function tooDeep(source: string): number | null {
  const { over } = nesting(source, MAX_NESTING)
  return over
}

// How deep the source nests, as the parser nests calls: a level for each open
// bracket, and for each prefix before an operand that is still to come (`-`,
// `*`, `?`, `&`, `mut`, and `[]`, `[*]`, `[4]` where no value stands before
// it). A run of prefixes ends at its operand; one before a bracket lasts as
// long as the bracket does. `over` is where it first goes deeper than `limit`.
export function nesting(source: string, limit = Infinity): { deepest: number; over: number | null } {
  // For each open bracket: the levels outside it
  const open: number[] = []
  let levels = 0
  let run = 0
  let afterOperand = false
  let deepest = 0
  let over: number | null = null
  const reach = (depth: number, at: number) => {
    deepest = Math.max(deepest, depth)
    if (depth > limit && over === null) over = at
  }
  const operand = () => {
    run = 0
    afterOperand = true
  }
  const prefix = (at: number) => {
    run++
    afterOperand = false
    reach(levels + run, at)
  }
  const openBracket = (at: number) => {
    open.push(levels)
    levels += run + 1
    run = 0
    afterOperand = false
    reach(levels, at)
  }
  let i = 0
  while (i < source.length && over === null) {
    const c = source[i]
    if (c === '/' && source[i + 1] === '/') {
      while (i < source.length && source[i] !== '\n') i++
    } else if (c === '/' && source[i + 1] === '*') {
      const end = source.indexOf('*/', i + 2)
      i = end < 0 ? source.length : end + 2
    } else if (c === '"' || c === "'") {
      i++
      while (i < source.length && source[i] !== c) i += source[i] === '\\' ? 2 : 1
      i++
      operand()
    } else if (/[A-Za-z0-9_]/.test(c)) {
      let j = i + 1
      while (j < source.length && /[A-Za-z0-9_]/.test(source[j])) j++
      if (source.slice(i, j) === 'mut') prefix(i)
      else operand()
      i = j
    } else if (c === '[' && !afterOperand && /^\[(\*|[0-9!?]*)\]/.test(source.slice(i, i + 64))) {
      prefix(i)
      i = source.indexOf(']', i) + 1
    } else if (c === '(' || c === '{' || c === '[') {
      openBracket(i)
      i++
    } else if (c === ')' || c === ']' || c === '}') {
      levels = open.pop() ?? 0
      operand()
      i++
    } else if (!afterOperand && '-~!&*?^'.includes(c)) {
      prefix(i)
      i++
    } else {
      if (!/\s/.test(c)) {
        run = 0
        afterOperand = false
      }
      i++
    }
  }
  return { deepest, over }
}

/**
 * Extract error information from a failed Ohm match result.
 */
function extractError(
  matchResult: ohm.FailedMatchResult,
  source: string,
  _filePath?: string,
): ParseError {
  const pos = matchResult.getRightmostFailurePosition()
  const expectedText = matchResult.getExpectedText()
  const expected = expectedText
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)

  // A body left open, which takes in the functions after it as nested ones,
  // is reported where the first of them is, as a missing }.
  const unclosed = unclosedBody(source, pos)
  if (unclosed) {
    const sentence = `Expected "}": the body that starts at line ${unclosed.opened} does not end before this declaration`
    const { line, col } = lineAndColumn(source, unclosed.at)
    return {
      message: `Line ${line}, col ${col}:\n${excerpt(source, unclosed.at)}\n${sentence}`,
      shortMessage: sentence,
      span: { start: unclosed.at, end: unclosed.at + 1 },
      expected: ['"}"'],
    }
  }

  // A let or global with no value, read whole so that a value was what
  // came next, is told where its declaration ends, not where the parser
  // stopped (the next line, or the end of the file). A mistake carried over
  // from another language gets a sentence that says what to write, at the
  // place it is about.
  const missing = (expectedText.includes('"="') ? missingValue(source, pos) : null) ?? commonMistake(source, pos, expectedText)
  if (missing) {
    const { line, col } = lineAndColumn(source, missing.at)
    return {
      message: `Line ${line}, col ${col}:\n${excerpt(source, missing.at)}\n${missing.sentence}`,
      shortMessage: missing.sentence,
      span: { start: missing.at, end: missing.at + 1 },
      expected,
    }
  }

  // Function syntax Encantis does not have gets a sentence saying what is
  // written instead, in place of the list of what was expected.
  const sentence = unsupportedFunctionSyntax(source, pos, expectedText) ?? removedForm(source, pos)
  if (sentence) {
    const lines = matchResult.message.split('\n')
    let last = lines.length - 1
    while (last >= 0 && !lines[last].startsWith('Expected')) last--
    if (last >= 0) lines.splice(last, lines.length - last, sentence)
    else lines.push(sentence)
    return { message: lines.join('\n'), shortMessage: sentence, span: { start: pos, end: pos + 1 }, expected }
  }

  return {
    message: matchResult.message,
    shortMessage: matchResult.shortMessage,
    span: { start: pos, end: pos + 1 },
    expected,
  }
}

export const NO_LAMBDAS = 'there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name'
export const BODY_IS_BLOCK = 'the body of an if, elif, else or loop is a block: write { ... } in place of => ...'
export const FN_IS_FUNC = 'a function is declared with func: func name(x: T) -> R { ... }'
export const FUNC_NOT_A_VALUE = 'a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name'
export const EXPORT_IN_BODY = 'export is written at module level: a function declared in a body cannot be exported'

// A lambda's parameter list: |x|, |a, b|, |x: u32| (P1 of the reference's
// list of syntax errors for function syntax)
const BAR_PARAMS = /^\|\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?(\s*,\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?)*\s*\|/
// `fn` as the first token of a statement or an item, or after ( or ,
// followed by a parameter list or a name and one (P4)
const FN_DECL = /(^|[{;(,])\s*\bfn(\(|\s+[A-Za-z_]\w*\()/g
// A function named fn, which P4 leaves alone
const DECLARES_FN = /(^|\W)func\s+fn\s*\(/
// `export` before a function, with or without its name (P6)
const EXPORT_FUNC = /^export(\s+"(?:[^"\\\n]|\\.)*")?\s+(inline\s+)?func(?!\w)/
// A keyword that starts a declaration, which the missing-} rule looks for at
// the start of the line where the error is
const DECLARATION_START = /^(func|inline|export|import|global|type|def|data|memory|enum|test)(?!\w)/
// What a line inside an open body starts with, at its first character, that
// the missing-} rule takes as a function of the module
const FUNCTION_START = /^(func|inline|export)(?!\w)/

// Where a syntax error at `pos` comes from a body that is not closed (the
// reference's rule 0 of the syntax errors for function syntax): `pos` is at
// the end of the input, or at the first character of a line that starts
// with a declaration keyword, and a line at or before it starts, at its
// first character, with func or export inside a { not closed before
// it. Braces are counted outside comments and strings. Gives the first such line's offset and the line of the
// outermost { open there.
function unclosedBody(source: string, pos: number): { at: number; opened: number } | null {
  const rest = source.slice(pos)
  const atLineStart = pos === 0 || source[pos - 1] === '\n'
  if (rest.trim() !== '' && !(atLineStart && DECLARATION_START.test(rest))) return null
  // Where each { still open is
  const open: number[] = []
  let i = 0
  const lineOf = (at: number) => source.slice(0, at).split('\n').length
  while (i <= pos && i < source.length) {
    if ((i === 0 || source[i - 1] === '\n') && open.length > 0 && FUNCTION_START.test(source.slice(i, i + 8))) {
      return { at: i, opened: lineOf(open[0]) }
    }
    const c = source[i]
    if (c === '/' && source[i + 1] === '/') {
      while (i < source.length && source[i] !== '\n') i++
    } else if (c === '/' && source[i + 1] === '*') {
      const end = source.indexOf('*/', i + 2)
      i = end < 0 ? source.length : end + 2
    } else if (c === '"' || c === "'") {
      i++
      while (i < source.length && source[i] !== c && source[i] !== '\n') i += source[i] === '\\' ? 2 : 1
      i++
    } else if (c === '{') {
      open.push(i)
      i++
    } else if (c === '}') {
      open.pop()
      i++
    } else {
      i++
    }
  }
  return null
}

// The line and column (from 1) of an offset
function lineAndColumn(source: string, at: number): { line: number; col: number } {
  const before = source.slice(0, at)
  const line = before.split('\n').length
  return { line, col: at - (before.lastIndexOf('\n') + 1) + 1 }
}

// The lines around an offset, with a caret under it, as the parser shows them
function excerpt(source: string, at: number): string {
  const lines = source.split('\n')
  const { line, col } = lineAndColumn(source, at)
  const shown = [line - 1, line, line + 1].filter((n) => n >= 1 && n <= lines.length)
  const width = String(Math.max(...shown)).length
  const out: string[] = []
  for (const n of shown) {
    out.push(`${n === line ? '> ' : '  '}${String(n).padStart(width)} | ${lines[n - 1]}`)
    if (n === line) out.push(`${' '.repeat(2 + width + 3 + col - 1)}^`)
  }
  return out.join('\n')
}

// The sentence for a let or a global that ends after its name, with no type
// and no value. Null for any other syntax error.
function missingValue(source: string, pos: number): { sentence: string; at: number } | null {
  const before = source.slice(0, pos).trimEnd()
  const line = before.slice(before.lastIndexOf('\n') + 1)
  const declared = /^\s*(?:export\s+)?(let|global)\s+[^=:]*$/.exec(line)
  if (!declared) return null
  // The declaration ends with its line: the parser stopped on a later one,
  // or at the end of the line. Stopped inside it, it could not read the
  // type (let x: ), global g: i512 = 0), which says so itself.
  const rest = source.slice(pos).split('\n')[0]
  const sameLine = !source.slice(before.length, pos).includes('\n')
  if (sameLine && rest.trim() !== '') return null
  const sentence = `a ${declared[1] === 'let' ? 'declaration' : 'global'} needs a type or a value`
  return { sentence, at: before.length }
}

// The words that are no names (the grammar's keyword rule)
const KEYWORD_LIST = 'if|elif|else|while|for|in|loop|do|match|break|continue|return|when|defer|func|let|set|global|data|def|type|enum|import|export|memory|inline|mut|extern|as|to|asbits|within|true|false|none|sizeof|comptime'
const KEYWORDS = new RegExp(`^(${KEYWORD_LIST})(?!\\w)`)
const KEYWORD = new RegExp(`^(${KEYWORD_LIST})$`)
// The classes a type parameter can have, which a capitalised word after
// `N:` may be a misspelling of (T: Ord)
const CLASSES = /^(type|int|float|eq|ord)$/

// The source with its comments blanked, line breaks kept, so that its
// offsets are the source's
function withoutComments(source: string): string {
  let out = ''
  let at = 0
  for (const piece of pieces(source, source.length)) {
    if (piece.kind !== 'comment') continue
    out += source.slice(at, piece.start) + source.slice(piece.start, piece.end).replace(/[^\n]/g, ' ')
    at = piece.end
  }
  return out + source.slice(at)
}

// The text with each string and literal in single quotes as one word of its
// length, so that what is in it is read as nothing else
function withoutQuotes(text: string): string {
  let out = ''
  let at = 0
  for (const piece of pieces(text, text.length)) {
    if (piece.kind !== 'quoted') continue
    out += text.slice(at, piece.start) + '_'.repeat(piece.end - piece.start)
    at = piece.end
  }
  return out + text.slice(at)
}

// Where the bracket that the one at `at` closes, or opens, is; -1 for none
function matching(bare: string, at: number): number {
  const step = ')]}'.includes(bare[at]) ? -1 : 1
  let depth = 0
  for (let i = at; i >= 0 && i < bare.length; i += step) {
    if ('([{'.includes(bare[i])) depth += step
    else if (')]}'.includes(bare[i])) depth -= step
    if (depth === 0) return i
  }
  return -1
}

// The type written at the start of text: [*]u8, *[4]mut u8, u32#(n + 1),
// (u8, u8), Vec(u8), (u32) -> u32; null where none is
function typeText(text: string): string | null {
  let i = 0
  for (;;) {
    i += /^(\?|\*|mut\s+|\s+)*/.exec(text.slice(i))?.[0].length ?? 0
    const length = text[i] === '[' ? matching(text, i) : -1
    if (length >= 0) {
      i = length + 1
      continue
    }
    const name = /^[A-Za-z_]\w*(#\w+|#(?=\())?/.exec(text.slice(i))?.[0] ?? ''
    i += name.length
    // ( starts a tuple, the bound of u32#(n + 1) or what Vec(u8) is given
    if (text[i] === '(' && (!name || name.endsWith('#') || /^[A-Z]/.test(name))) {
      const close = matching(text, i)
      if (close < 0) return null
      i = close + 1
    } else if (!name) return null
    const arrow = /^\s*->/.exec(text.slice(i))
    if (!arrow) return text.slice(0, i)
    i += arrow[0].length
  }
}

// Where the last word of text before `end` starts; `end` where there is none
function wordStart(bare: string, end: number): number {
  let i = end
  while (i > 0 && /\w/.test(bare[i - 1])) i--
  return i
}

// The offset past the last character before `end` that is no space
function spaceStart(bare: string, end: number): number {
  let i = end
  while (i > 0 && /\s/.test(bare[i - 1])) i--
  return i
}

// Where the type that ends `bare` at `end` starts; -1 where none ends there.
// A name before a ( is of the type where it starts with a capital letter.
function typeStart(bare: string, end: number): number {
  let i = end
  if (bare[i - 1] === ')') {
    i = matching(bare, i - 1)
    if (i < 0) return -1
    const name = wordStart(bare, bare[i - 1] === '#' ? i - 1 : i)
    if (bare[i - 1] === '#' || /[A-Z]/.test(bare[name])) i = name
  } else {
    i = wordStart(bare, i)
    if (i === end) return -1
    if (bare[i - 1] === '#') i = wordStart(bare, i - 1)
  }
  for (;;) {
    const at = spaceStart(bare, i)
    if (bare[at - 1] === '*' || bare[at - 1] === '?') i = at - 1
    else if (bare[at - 1] === ']') i = matching(bare, at - 1)
    else if (bare.slice(wordStart(bare, at), at) === 'mut') i = at - 3
    else if (bare.slice(at - 2, at) === '->') return typeStart(bare, spaceStart(bare, at - 2))
    else return i
    if (i < 0) return -1
  }
}

// Whether an operand ends at `end`, which a ( or [ after it goes on and a -
// after it is subtracted from. No keyword ends one but a value and sizeof,
// nor does assert where it starts a statement.
function endsOperand(code: string, bare: string, end: number): boolean {
  const start = wordStart(bare, end)
  const word = bare.slice(start, end)
  if (!word) return /[)\]}]/.test(bare[end - 1] ?? '') || bare.slice(end - 2, end) === '.*'
  if (word === 'assert') return !startsStatement(code, start)
  return !KEYWORD.test(word) || /^(true|false|none|sizeof)$/.test(word)
}

// Where the operand that ends at `end` starts, read backwards once: a name,
// a number, a literal, a value in brackets or a braced if, with the fields,
// indexes and calls after it. -1 where it is none of these.
function operandStart(code: string, bare: string, end: number): number {
  let i = spaceStart(bare, end)
  for (;;) {
    const c = bare[i - 1]
    if (c === '*' && bare[i - 2] === '.') i -= 1
    else if (c === ')' || c === ']') {
      i = matching(bare, i - 1)
      if (i < 0) return -1
      // A call or an index goes on an operand before it; a ( on the next
      // line starts a statement
      const prior = spaceStart(bare, i)
      if (!endsOperand(code, bare, prior) || (c === ')' && bare.slice(prior, i).includes('\n'))) return i
      i = prior
      continue
    } else if (c === '}') {
      // The if of the last block of a braced one
      for (let word = ''; word !== 'if'; ) {
        if (bare[i - 1] !== '}') return -1
        i = matching(bare, i - 1)
        if (i < 0) return -1
        i = spaceStart(bare, i)
        word = bare.slice(wordStart(bare, i), i)
        for (; word !== 'if' && word !== 'elif' && word !== 'else'; word = bare.slice(wordStart(bare, i), i)) {
          // Back over the condition, a word or a bracket at a time
          if (')]'.includes(bare[i - 1])) i = matching(bare, i - 1)
          else i = word ? i - word.length : i - 1
          if (i <= 0 || '([{},;'.includes(bare[i - 1])) return -1
          i = spaceStart(bare, i)
        }
        i = spaceStart(bare, i - word.length)
        if (word === 'if') i = bare.indexOf('if', i)
      }
      return i
    } else {
      const word = wordStart(bare, i)
      if (word === i || !endsOperand(code, bare, i)) return -1
      i = word
      // The rest of a number, 5.0e-2
      if (/\d/.test(bare[i]) && /[+-]/.test(bare[i - 1] ?? '')) {
        const exponent = /^\d*[eE]$/.test(bare.slice(wordStart(bare, i - 1), i - 1))
        if (exponent) i = wordStart(bare, i - 1)
      }
    }
    // What a . comes before is of the operand before it, or a number's (a
    // .. is a range's)
    const dot = spaceStart(bare, i)
    if (bare[dot - 1] !== '.' || bare[dot - 2] === '.') {
      // The - of a number is part of it, where it subtracts from nothing
      const minus = /\d/.test(bare[i]) && bare[i - 1] === '-' && !endsOperand(code, bare, spaceStart(bare, i - 1))
      return minus ? i - 1 : i
    }
    i = spaceStart(bare, dot - 1)
  }
}

// The text on one line, or null where that could be read otherwise: a block
// has statements, and a ( on the next line starts one
function onOneLine(text: string): string | null {
  const bare = withoutQuotes(text)
  if (text.includes('\n') && (bare.includes('{') || /\n\s*\(/.test(bare))) return null
  return text.replace(/"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\s+/g, (piece) => (/^\s/.test(piece) ? ' ' : piece))
}

const ONE_CONVERSION = 'a value takes one conversion: write the first in parentheses'

// Whether `op` ('' for an annotation) converts a value of the one type, as it
// is written, to the other. Numbers only: what else a name is, the parser
// does not know, and an annotation to it is not certain.
function converts(from: string, op: string, to: string): boolean {
  const number = /^([iuf])(\d+)$/
  const [f, t] = [number.exec(from), number.exec(to)]
  if (!f || !t) return op !== ''
  const [floating, toFloat] = [f[1] === 'f', t[1] === 'f']
  const [bits, toBits] = [Number(f[2]), Number(t[2])]
  if (op === 'to') return true
  if (op === 'within') return floating && !toFloat && (toBits === 32 || toBits === 64)
  if (op === 'asbits') return floating !== toFloat && bits === toBits
  if (op === 'as' && floating === toFloat) return floating ? bits <= toBits : bits <= 32 || toBits >= 64
  return op === '' && typeAssignable(primitive(to as PrimitiveName), primitive(from as PrimitiveName))
}

// Whether a first conversion, or annotation, of a literal is one it takes:
// 256:u8 is not. True of what is no literal.
function literalTakes(operand: string): boolean {
  if (/^['"]/.test(operand)) return !/['"]\s*:/.test(operand)
  if (!/^[-\d]/.test(operand)) return true
  const m = /^(-?)((?:0x[\da-f]+|0b[01]+|\d+))(\.\d\S*?)?\s*(:|as|to|asbits|within)\s*([iuf]\d+)$/i.exec(operand)
  if (!m) return false
  const [, sign, digits, fraction, op, type] = m
  if (fraction) return op === ':' ? type[0] === 'f' : converts('f64', op, type)
  const value = sign ? -BigInt(digits) : BigInt(digits)
  if (op === ':') return literalFits(comptimeInt(value), primitive(type as PrimitiveName))
  return literalFits(comptimeInt(value), primitive('i32')) && converts('i32', op, type)
}

// The sentence for a second conversion or annotation, `here`, after an
// operand that has one, x to u32 as u8 or x as u8:u32: each takes one, and
// the first goes in parentheses. It is written out where the operand is
// certain, short and parses so. Null where `before` ends with no conversion.
function secondConversion(code: string, before: string, here: string): string | null {
  const bare = withoutQuotes(before)
  const type = typeStart(bare, before.length)
  const at = type < 0 ? -1 : spaceStart(bare, type)
  const annotated = bare[at - 1] === ':'
  const word = wordStart(bare, at)
  if (type < 0 || (!annotated && !/^(as|to|asbits|within)$/.test(bare.slice(word, at)))) return null
  const start = operandStart(code, bare, annotated ? at - 1 : word)
  // (let x: u32 as u8 declares x, and converts nothing)
  const prior = before.slice(0, start < 0 ? word : start).trimEnd()
  if (annotated && (declaredThing(prior) || /\bcomptime$/.test(prior))) return null
  // (nor does a field's, in a type: p: (x: u32 as u8))
  if (annotated && /[(,]$/.test(prior) && /^[A-Za-z_]\w*\s*:/.test(before.slice(start))) return null
  const operand = start < 0 || before.length - start > 400 ? null : onOneLine(before.slice(start))
  // (in (x:u16 as u8 as u32), x is the name of a field)
  if (!operand || /^([iuf]\d+|bool)(?!\w)/.test(operand) || !literalTakes(operand)) return ONE_CONVERSION
  // An annotated name in parentheses is a struct of a field of that name,
  // (x:u32): the name goes in parentheses of its own, ((x):u32)
  let write = annotated ? operand.replace(/^([A-Za-z_]\w*)(?=\s*:)/, '($1)') : operand
  const conversion = /^\s*(?:(as|to|asbits|within)\s+|:\s*)/
  let rest = here
  let from = before.slice(type)
  for (let next = conversion.exec(rest); next; next = conversion.exec(rest)) {
    const to = typeText(rest.slice(next[0].length, next[0].length + 80))
    if (!to || write.length > 80 || !converts(from, next[1] ?? '', to)) return ONE_CONVERSION
    write = next[1] ? `(${write}) ${next[1]} ${to}` : `(${write}):${to}`
    from = to
    rest = rest.slice(next[0].length + to.length)
  }
  return write.length <= 80 && !write.includes('\n') && grammar.match(write, 'Expr').succeeded() ? `${ONE_CONVERSION}, ${write}` : ONE_CONVERSION
}

// The operand at `from` where it is simple and whole, so that a rewrite of
// it is right: a name and its fields and indexes, with no space in it (p,
// ps[i].next), followed by no other suffix, word or quote: a . or a [ goes
// on on the next line too. Null for anything else
function simpleOperand(code: string, from: number): string | null {
  const operand = /^([a-z_]\w*)(\.\w+|\[\w+\])*/.exec(code.slice(from))
  if (!operand || KEYWORD.test(operand[1])) return null
  return /^(\s*[.[]|[ \t]*[(["'\w])/.test(code.slice(from + operand[0].length)) ? null : operand[0]
}

// The value of an assignment, from the text after its operator: the rest of
// the line where that is an expression (or is one and the } of its block),
// and '…' where it is not.
function assignedValue(rest: string): string {
  const line = rest.split('\n')[0].trim()
  for (const text of [line, line.replace(/\s*\}+$/, '')]) {
    if (text && text.length <= 40 && grammar.match(text, 'Expr').succeeded()) return text
  }
  return '…'
}

// The parts of a parenthesized list, at its top level; null where the text
// is no list in parentheses.
function listParts(text: string): string[] | null {
  if (!text.startsWith('(') || !text.endsWith(')')) return null
  const parts: string[] = []
  let depth = 0
  let start = 1
  for (let i = 1; i < text.length - 1; i++) {
    const c = text[i]
    if ('([{'.includes(c)) depth++
    else if (')]}'.includes(c) && --depth < 0) return null
    else if (c === ',' && depth === 0) {
      parts.push(text.slice(start, i).trim())
      start = i + 1
    }
  }
  parts.push(text.slice(start, text.length - 1).trim())
  return depth === 0 ? parts : null
}

// What reaches the place a target names, and the accesses after it:
// view(F, p)[..n] is view(F, p) and [..n]. The accesses are empty where the
// target is a value of its own (5, f(), a + b).
function placeBase(target: string): { base: string; accesses: string } {
  let end = target.length
  for (;;) {
    const rest = target.slice(0, end)
    const member = /\.\s*(\*|\w+)$/.exec(rest)
    if (member) {
      end -= member[0].length
      continue
    }
    if (!rest.endsWith(']')) break
    let depth = 0
    let i = end - 1
    for (; i >= 0; i--) {
      if (target[i] === ']') depth++
      else if (target[i] === '[' && --depth === 0) break
    }
    // [..] after a ] or a name is an access; a [ that starts the target is an array
    if (i <= 0) break
    end = i
  }
  return { base: target.slice(0, end).trimEnd(), accesses: target.slice(end).trim() }
}

// A maker of names that no name the source writes has, nor one made before:
// a let of one would declare it again or hide it
function freshNames(...texts: string[]): (base: string) => string {
  const written = new Set(texts.join(' ').match(/[A-Za-z_]\w*/g) ?? [])
  return (base) => {
    let name = /^\d/.test(base) || KEYWORD.test(base) ? `v_${base}` : base
    const first = name
    for (let n = 2; written.has(name); n++) name = `${first}${n}`
    written.add(name)
    return name
  }
}

// Why a target that does not start with a name is no place, and what to
// write: a pattern of places assigns variables only; a place reached
// through a value is reached through a binding of it; a value alone is none.
function placeProblem(target: string, op: string, value: string, code = ''): string {
  const parts = listParts(target)
  if (parts && parts.length > 1) {
    const and = (texts: string[]) => texts.length < 3 ? texts.join(' and ') : `${texts.slice(0, -1).join(', ')} and ${texts.at(-1)}`
    const values = value.startsWith('(') ? listParts(value) : null
    if (op) {
      const each = values?.length === parts.length ? `: ${and(parts.map((part, i) => `'${part} ${op}= ${values[i]}'`))}` : ''
      return `a tuple pattern takes only '=', and assigns variables only: apply '${op}=' to each place separately${each}`
    }
    const fresh = freshNames(code, target, value)
    const nameOf = (part: string) => fresh(part.replace(/\W+/g, '_').replace(/^_+|_+$/g, '').toLowerCase() || 'v')
    // Where the value is a list of the parts, each part goes to its place:
    // directly where its value reads nothing the assignment may change (a
    // literal, a variable not assigned), through a binding where it does
    const flat = (place: string, val: string | null): [string, string][] | null => {
      const places = listParts(place)
      if (!places || places.length < 2) return [[place, val ?? '']]
      const vals = val === null ? null : listParts(val)
      if (!vals || vals.length !== places.length) return null
      const out: [string, string][] = []
      for (const [i, p] of places.entries()) {
        const sub = flat(p, vals[i])
        if (!sub) return null
        out.push(...sub)
      }
      return out
    }
    const pairs = value === '…' ? null : flat(target, value)
    if (pairs) {
      const assigned = new Set(target.match(/[A-Za-z_]\w*/g) ?? [])
      const reads = (v: string) => {
        const bare = v.replace(/"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\b\d(?:[eE][+-]|[\w.])*/g, '')
        return /[.[(]/.test(bare) || (bare.match(/[A-Za-z_]\w*/g) ?? []).some((n) => assigned.has(n))
      }
      const bound = pairs.filter(([, v]) => reads(v)).map(([p, v]) => [p, v, nameOf(p)])
      const binding = bound.length === 0 ? ''
        : bound.length === 1 ? `'let ${bound[0][2]} = ${bound[0][1]}', then `
        : `'let (${bound.map((b) => b[2]).join(', ')}) = (${bound.map((b) => b[1]).join(', ')})', then `
      const sets = pairs.map(([p, v]) => `'${p} = ${bound.find((b) => b[0] === p)?.[2] ?? v}'`)
      return `a pattern assigns variables only, not fields or elements: write ${binding}${and(sets)}`
    }
    // Otherwise a binding of the same shape, a name for each place
    const sets: string[] = []
    const shape = (place: string): string => {
      const places = listParts(place)
      if (places && places.length > 1) return `(${places.map(shape).join(', ')})`
      const name = nameOf(place)
      sets.push(`'${place} = ${name}'`)
      return name
    }
    const pattern = shape(target)
    return `a pattern assigns variables only, not fields or elements: write 'let ${pattern} = ${value}', then ${and(sets)}`
  }
  const { base, accesses } = placeBase(target)
  if (!accesses) return `${target.length <= 40 ? `'${target}'` : 'this'} is a value, not a place: a place is a variable, or a field, element or .* reached from one`
  const inner = listParts(base)?.length === 1 ? base.slice(1, -1).trim() : base
  const call = /^([a-z_]\w*)\s*\(/.exec(inner)
  const shown = inner.length <= 40 ? inner : call ? `${call[1]}(…)` : '…'
  const v = freshNames(code, target, value)('v')
  // A cast to a const address reaches memory nothing is written through
  const bound = shown.replace(/\b(as|to)\s+(\[\*\]|\*|\[\])(?!\s*mut\b)/, '$1 $2mut ')
  const fix = `'let ${v} = ${bound}', then '${v}${accesses} ${op}= ${value}'`
  // A view, a cast to an address or a .* reaches memory; a call's result
  // may be a struct of its own, which no assignment changes
  const pointer = /^view\s*\(/.test(inner) || /\b(as|to)\s+(\[\*\]|\*|\[\])/.test(inner) || accesses.startsWith('.*')
  return pointer ? `a place being assigned starts with a name: bind what it is reached through first, ${fix}`
    : `a place being assigned starts with a name: where ${shown} gives a pointer, bind it first, ${fix}`
}

// The sentence for stars before an operand: its rewrite where the operand is
// simple, and the advice alone where it is not. An element's index may have
// to be checked before what it points to is read.
function dereference(stars: string, operand: string | null): string {
  if (!operand) return `a * before a value is no dereference: write '.*' after the pointer`
  if (operand.includes('[')) return `'${stars}${operand}' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not known to be in range is taken with if let first`
  return `'${stars}${operand}' is no dereference: write '${operand}${'.*'.repeat(stars.length)}'`
}

// The text before the ( that `before` is inside of, or null outside one
function opener(before: string): string | null {
  const bare = withoutQuotes(before)
  let depth = 0
  for (let i = bare.length - 1; i >= 0; i--) {
    if (bare[i] === ')') depth++
    else if (bare[i] === '(' && depth-- === 0) return before.slice(0, i).trimEnd()
  }
  return null
}

// What a name declared at the end of `before` would name, from what comes
// before it: a function, a variable, a parameter, ...; null where it is no
// declaration (an argument, a tuple).
function declaredThing(before: string): string | null {
  if (/(^|\W)func$/.test(before)) return 'function'
  if (/(^|\W)(let|global|for)$/.test(before) || /(^|\W)for\s+[a-z_]\w*\s*,$/.test(before)) return 'variable'
  if (/(^|\W)def$/.test(before)) return 'def'
  if (/(^|\W)data$/.test(before)) return 'data block'
  if (!/[(,]$/.test(before)) return null
  // In parentheses: what they follow says what is declared in them
  const open = opener(before)
  if (open === null) return null
  if (/(^|\W)func(\s+[A-Za-z_]\w*)?$/.test(open)) return 'parameter'
  if (/(^|\W)let$/.test(open)) return 'variable'
  if (/(^|\n)\s*type\s+[A-Z]\w*\s*=(\s*extern)?$/.test(open) || open.endsWith('->')) return 'field'
  // A variant's payload: enum Shape { Circle(r: f32) }
  if (/(^|\n)\s*enum\s+[A-Z]\w*\s*\{[^}]*[\s{,][A-Z]\w*$/.test(open)) return 'field'
  return null
}

// A snake_case name for a capitalised one (N is n, BufLen buf_len), or null
// where that is a keyword (Data)
function snakeName(name: string): string | null {
  const snake = name.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase()
  return KEYWORD.test(snake) ? null : snake
}

// Whether the ( that `before` is inside of is a call's: it follows a
// lower-case name that is no keyword (f(, x.f(), and starts no function's
// parameters. A type is never called with a lower-case name.
function inCall(before: string): boolean {
  const open = opener(before)
  if (open === null || /(^|\W)func(\s+[A-Za-z_]\w*)?$/.test(open)) return false
  const callee = /(^|\W)([a-z_]\w*)$/.exec(open)?.[2]
  return callee !== undefined && !KEYWORD.test(callee)
}

// A new line can continue an expression, including a call's argument list.
// Only offer statement advice inside a body, outside any open ( or [ in it.
function startsStatement(code: string, at: number): boolean {
  const before = code.slice(0, at).trimEnd()
  if (!before || before.endsWith('{')) return true
  if (!/([\w)\]}"']|\.\*)$/.test(before) || /\b(return|when|if|while|defer|in)$/.test(before)) return false
  const stack: string[] = []
  const quoted = pieces(before, before.length)
  let next = quoted.next().value
  for (let i = 0; i < before.length; i++) {
    if (next && i === next.start) {
      i = next.end - 1
      next = quoted.next().value
    } else if ('([{'.includes(before[i])) stack.push(before[i])
    else if (')]}'.includes(before[i])) stack.pop()
  }
  return stack.at(-1) === '{'
}

// The sentence for a syntax error at `pos` that is a mistake carried over
// from another language (let mut, a capitalised or reserved name, a C
// dereference, a function without a body, a Rust pattern), with the offset
// it is about; null for any other. Each looks at the tokens around `pos`
// only, comments left out, so a program that parses never reaches one.
function commonMistake(source: string, pos: number, expected: string): { sentence: string; at: number } | null {
  const code = withoutComments(source)
  const here = code.slice(pos)
  const before = code.slice(0, pos).trimEnd()
  // let mut x = 0, for mut i in n, let (mut a, b) = g(), func f(mut x: u32)
  // (let mut = 1 and for mut in xs give the name mut, a keyword's: below)
  if (/^mut\s+(?!in(?!\w))[\w(]/.test(here)) {
    if (/(^|\W)let$/.test(before)) return { sentence: `there is no 'let mut': every let can be assigned; remove 'mut'`, at: pos }
    if (/(^|\W)for(\s+[a-z_]\w*\s*,)?$/.test(before)) {
      return { sentence: `a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it`, at: pos }
    }
    const thing = /^mut\s+[a-z_]/.test(here) ? declaredThing(before) : null
    if (thing === 'variable' || thing === 'parameter') return { sentence: `there is no 'mut' before a name: every ${thing} can be assigned; remove 'mut'`, at: pos }
  }
  // let &a = x, if let &a = &buf[i]. What is bound may not be one that can be
  // (the address of what is in registers), so no line is written out.
  const ref = /^&\s*([a-z_]\w*)\s*=(?![=>])\s*(&?)/.exec(here)
  if (ref && /(^|\W)let$/.test(before)) {
    const [, name, address] = ref
    if (KEYWORD.test(name)) return { sentence: `a binding takes no &, and '${name}' is a keyword: remove the &, and choose another name`, at: pos }
    // Only if let binds the pointer itself: a let of an address that may be
    // out of range is an optional
    const reads = address && /(^|\W)(if|elif)\s+let$/.test(before) && /^[a-z]/.test(name)
    return { sentence: `a binding takes no &: remove the & before '${name}'${reads ? `, then '${name}.*' reads or writes what it points to` : ''}`, at: pos }
  }
  // (a : before anything but a type is one of another language's, if x as u8:)
  const converted = /^(as|to|asbits|within)\s|^:[ \t]*([iuf]\d|bool(?!\w)|[A-Z(*?[])/.test(here) ? secondConversion(code, before, here) : null
  if (converted) return { sentence: converted, at: pos }
  // A name imported alone, without its parentheses: the declaration on the
  // next line reads as its own
  const alone = /(?:^|\W)import\s+("(?:\.{0,2}\/)[^"\n]*")\s+"([A-Za-z]\w*)"(?:$|[ \t]*\n\s*(?:func|def|global|type)\s+(\w+)[^\n]*$)/.exec(before)
  if (alone && alone[2] !== alone[3]) return { sentence: `a name imported alone goes in parentheses: import ${alone[1]} ("${alone[2]}")`, at: pos }
  // An import in a group names what it imports, "name" func name(...)
  const opened = opener(before)
  const unnamed = /^(func|global)\s+([A-Za-z_]\w*)/.exec(here)
  if (unnamed && opened !== null && /(^|\W)import\s+"[^"\n]*"$/.test(opened) && /[(\n]$/.test(code.slice(0, pos).replace(/[ \t]+$/, ''))) {
    if (KEYWORD.test(unnamed[2])) return { sentence: `'${unnamed[2]}' is a keyword: choose another name`, at: pos + here.indexOf(unnamed[2], unnamed[1].length) }
    return { sentence: `an import names what it imports: write '"${unnamed[2]}" ${unnamed[1]} ${unnamed[2]}${unnamed[1] === 'func' ? '(…)' : ': …'}'`, at: pos }
  }
  // A keyword used as a name, including a field or a comptime parameter.
  // In a declaration, "func set()" names a function even though the
  // statement "set ..." has its own diagnostic.
  const keyword = KEYWORDS.exec(here)?.[1]
  if (keyword && /^\w+\s*(?:[:=(,).\[\]}]|in\b|$)/.test(here)) {
    // (and a named argument: copy(to: x))
    const argument = /^\w+\s*:/.test(here) && /[(,]$/.test(before) && inCall(before)
    const name = declaredThing(before) || before.endsWith('.') || /\bcomptime$/.test(before) || argument
    if (name || (expected.includes('not a keyword') && !removedForm(source, pos) && !unsupportedFunctionSyntax(source, pos, expected))) {
      return { sentence: `'${keyword}' is a keyword: choose another name`, at: pos }
    }
  }
  // A capitalised name where a name is declared: let N = 5, (N: u32), for X in xs
  const upper = /^([A-Z]\w*)(\s*[:=,)]|\s+in(?!\w))/.exec(here)
  const upperBefore = /(^|[(,])\s*([A-Z]\w*)(\s*:)?$/.exec(before)
  let capital: { name: string; at: number; thing: string | null } | null = null
  if (upper) capital = { name: upper[1], at: pos, thing: declaredThing(before) }
  if (!capital?.thing && upperBefore && (upperBefore[3] ? !CLASSES.test(/^\w*/.exec(here)?.[0].toLowerCase() ?? '') : here.startsWith(':'))) {
    const at = before.length - upperBefore[0].length + upperBefore[0].indexOf(upperBefore[2])
    capital = { name: upperBefore[2], at, thing: declaredThing(code.slice(0, at).trimEnd()) }
  }
  if (capital?.thing) {
    const { name, at, thing } = capital
    const lower = snakeName(name)
    const write = lower ? `: write '${lower}'` : ''
    return { sentence: `'${name}' starts with an upper-case letter, so it names a type; a ${thing}'s name starts with a lower-case letter${write}`, at }
  }
  // *p = v at the start of a line, also after another statement, where the
  // line break was read as a multiplication and the parser stops at the =
  const lineStart = code.lastIndexOf('\n', pos - 1) + 1
  const lead = /^([ \t]*)(\*+)/.exec(code.slice(lineStart))
  if (lead) {
    const starAt = lineStart + lead[1].length
    const operand = simpleOperand(code, starAt + lead[2].length)
    const end = starAt + lead[2].length + (operand?.length ?? 0)
    const assign = /^[ \t]*(<<|>>|[-+*/%&|^])?=(?![=>])/.exec(code.slice(end))
    if (operand && assign && pos >= starAt && pos <= end + assign[0].length && startsStatement(code, starAt)) return { sentence: dereference(lead[2], operand), at: starAt }
  }
  // A compound operator may have been read up to its final =.
  const assign = /^(<<<|>>>|<<|>>|[-+*/%&|^])?=(?![=>])/.exec(here)
  if (assign) {
    const start = Math.max(lineStart, before.lastIndexOf('{') + 1)
    const line = code.slice(start, pos).trimStart()
    const at = pos - line.length
    const op = /(?<!\.)(<<<|>>>|<<|>>|[-+*/%&|^])$/.exec(line)?.[0] ?? ''
    const target = line.slice(0, line.length - op.length).trimEnd()
    if (target && startsStatement(code, at)) {
      const compound = op || assign[1] || ''
      const value = assignedValue(code.slice(pos + assign[0].length))
      if (compound && target.startsWith('(') && grammar.match(target, 'Pattern').succeeded()) {
        // (b) += 1: a name in parentheses is a pattern of one
        const lone = /^\(\s*([a-z_]\w*)\s*\)$/.exec(target)?.[1]
        if (lone) return { sentence: `a name in parentheses is a pattern, which takes only '=': write '${lone} ${compound}= ${value}'`, at }
        return { sentence: `a tuple pattern takes only '=': apply '${compound}=' to each variable separately`, at }
      }
      if (grammar.match(target, 'PostfixExpr').succeeded() && grammar.match(target, 'LValue').failed()) {
        return { sentence: placeProblem(target, compound, value, code), at }
      }
    }
  }
  // *p where an operand was wanted; a ** b is no dereference
  if (here.startsWith('*') && expected.includes('"~"')) {
    if (code[pos - 1] === '*') return { sentence: 'there is no ** operator', at: pos - 1 }
    const stars = /^\*+/.exec(here)?.[0] ?? ''
    const name = /^[a-z_]\w*/.exec(code.slice(pos + stars.length))?.[0]
    if (name && !KEYWORD.test(name)) return { sentence: dereference(stars, simpleOperand(code, pos + stars.length)), at: pos }
  }
  // f(*p): in a call's arguments, where a type can be too, the parser reads
  // *p as a pointer type and stops at p. Only a call's, and only a name that
  // is no type's: anywhere else it is a type.
  const argStars = /[(,]\s*(\*+)$/.exec(before)?.[1]
  const argument = argStars && inCall(before) ? /^[a-z_]\w*/.exec(here)?.[0] : undefined
  if (argStars && argument && !KEYWORD.test(argument) && !/^([iuf]\d+|bool)$/.test(argument)) return { sentence: dereference(argStars, simpleOperand(code, pos)), at: before.length - argStars.length }
  // func sqrt(x: f64) -> f64, with no body: the parser stops on the next
  // line, at the end of the file, or at a ; after it (a C prototype)
  const bodyWanted = expected.includes('"{"') || expected.includes('"=>"')
  if (bodyWanted && (code.slice(before.length, pos).includes('\n') || /^[ \t\r]*(\n|$)/.test(here) || here.startsWith(';'))) {
    const body = bodyless(before)
    if (body?.typeResult) return { sentence: `a generic type needs a body: '=> T', the type it is`, at: before.length }
    if (body) {
      const builtin = !body.exported && BUILTIN_NAMES.has(body.name) ? `; '${body.name}' is a builtin, so no declaration is needed` : ''
      return { sentence: `a function needs a body: '{ ... }' or '=> expr'${builtin}`, at: before.length }
    }
  }
  return null
}

// The function whose signature `before` (comments left out) ends with, where
// it has no body: its name ('' for none), whether it is exported, and
// whether its result is `type` (a generic type); null where `before` ends
// with anything else.
function bodyless(before: string): { name: string; exported: boolean; typeResult: boolean } | null {
  const starts = [...before.matchAll(/(^|\n)[ \t]*(export(\s+"[^"\n]*")?\s+)?func(?!\w)/g)]
  const last = starts.at(-1)
  if (!last) return null
  const signature = before.slice((last.index ?? 0) + last[0].length)
  // func name(x: T) -> R, or func name T -> R (a single unnamed parameter)
  const name = /^\s*([A-Za-z_]\w*)?\s*(?=[(A-Za-z_*[?])/.exec(signature)
  if (!name || /[{}=;]/.test(signature)) return null
  let depth = 0
  for (const c of signature) {
    if (c === '(') depth++
    else if (c === ')' && --depth < 0) return null
  }
  if (depth !== 0 || !/[\w)\]]$/.test(signature) || signature.trim() === (name[1] ?? '')) return null
  return { name: name[1] ?? '', exported: last[2] !== undefined, typeResult: /->\s*type$/.test(signature) }
}

// The sentence for a syntax error at `pos` that is a form the language had
// and no longer has, saying what is written instead; null for any other.
function removedForm(source: string, pos: number): string | null {
  const here = source.slice(pos)
  const before = source.slice(0, pos).trimEnd()
  if (/^set(?!\w)/.test(here)) return 'set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v'
  if (/^match(?!\w)/.test(here)) return 'match was removed: write if, elif and else, and take an enum apart with if let and elif let, if let Rgb(r, g, b) = c { ... } elif let Grey(v) = c { ... }'
  if (here.startsWith(',') && /(^|\W)let\s+[a-z_]\w*$/.test(before)) return 'a let takes several names in parentheses: let (a, b) = v'
  if (/^host(?!\w)/.test(here) && before.endsWith('=')) return 'host types (type X = host) were removed'
  if (/^i(128|256|512)(?!\w)/.test(here)) return `${here.slice(0, 4)} was removed: the wide integers are unsigned, u128, u256 and u512`
  if (/^(int|float)\(/.test(here)) return `${here.startsWith('int') ? 'int(N)' : 'float(N)'} was removed: the type of a constant is not written`
  if (/^_\s*\]/.test(here) && before.endsWith('[')) return '[_]T was removed: write the length, [3]T'
  if (/^[?#]\s*\]/.test(here) && before.endsWith('[')) return `[${here[0]}]T was removed: store a sequence as a []T, its address and its length`
  if (/^!\s*(\*|\[\s*\*)/.test(here)) return '!*T was removed: address 0 is none, so a ?*T is one word, 0 for none: write ?*T'
  if (here.startsWith('|') && /[-+*]$/.test(before)) return 'saturating operators (+| -| *|) were removed: compute in a wider type and clamp with min and max'
  if (here.startsWith('`')) return 'template literals were removed: write the pieces as a list, &["Hi ", name, "!"]'
  if (here.startsWith('{') && /(^|\W)test$/.test(before)) return 'a test needs a name: test "what it checks" { ... }'
  if (here.startsWith(':') && /(^|\W)def\s+[a-z_]\w*$/.test(before)) return 'a def\'s type is written on its value: def x = 5:u32'
  // (a size in any base: 0x10, 0b1)
  if (/^\d/.test(here) && /(^|\W)memory\s+\d\w*$/.test(before)) return 'memory takes one size, its pages at the start: memory 1'
  if (/^data(?!\w)/.test(here) && /(^|\W)sizeof$/.test(before)) return 'sizeof data was removed'
  if (here.startsWith('u{') && before.endsWith('\\')) {
    // In single quotes a codepoint is one character, not its UTF-8 bytes
    const literal = pieceAt(source, pos)
    return literal && source[literal.start] === "'" ? "\\u{...} escapes were removed: write the character itself, 'é', or its number" : '\\u{...} escapes were removed: write the UTF-8 bytes, \\xHH each'
  }
  return null
}

// Whether `before` ends where an if, elif, else or loop has its body: going
// back over what is in parentheses, brackets and braces, the first of these
// words that no block after it belongs to. What encloses the end, and another
// `=>`, begins something else.
function awaitsBody(before: string): boolean {
  let depth = 0
  let blocks = 0
  for (const { 0: token } of [...before.matchAll(/[()[\]{}]|=>|\b(?:if|elif|else|while|for|loop)\b/g)].reverse()) {
    if (/[)\]}]/.test(token)) {
      if (token === '}' && depth === 0) blocks++
      depth++
    } else if (/[([{]/.test(token)) {
      if (--depth < 0) return false
    } else if (depth === 0) {
      if (token === '=>') return false
      if (blocks === 0) return true
      blocks--
    }
  }
  return false
}

// The sentence for a syntax error at `pos` that is function syntax Encantis
// does not have, tried in the order P4, P1, P2, P3, P5, P6; null for any
// other syntax error, which keeps the parser's list. Each rule is on the
// tokens at or before `pos`, so a program that parses never reaches one.
function unsupportedFunctionSyntax(source: string, pos: number, expected: string): string | null {
  const lineStart = source.lastIndexOf('\n', pos - 1) + 1
  const lineEnd = source.indexOf('\n', pos) < 0 ? source.length : source.indexOf('\n', pos)
  const line = source.slice(lineStart, lineEnd)
  // P4: fn twice(x: u32) ..., xs.any(fn(x) { ... }). At module level the
  // parser fails at the `fn` itself. Not in a file that declares a function
  // named fn, where fn(x) is a call of it.
  for (const m of DECLARES_FN.test(source) ? [] : line.matchAll(FN_DECL)) {
    const fnAt = lineStart + (m.index ?? 0) + m[0].indexOf('fn', m[1].length)
    if (fnAt <= pos) return FN_IS_FUNC
  }
  const here = source.slice(pos)
  const arrowExpected = expected.includes('"=>"')
  // P1: |x| x > n, || true
  if (!arrowExpected && (here.startsWith('||') || BAR_PARAMS.test(here))) return NO_LAMBDAS
  // The body of an if, elif, else or loop is a block: if c => x
  if (here.startsWith('=>') && awaitsBody(withoutQuotes(withoutComments(source)).slice(0, pos))) return BODY_IS_BLOCK
  // P2: (x) => ..., x => ...
  if (here.startsWith('=>')) {
    const before = source.slice(0, pos).trimEnd()
    if (/(\)|[A-Za-z_]\w*)$/.test(before) && !/(^|\W)\d\w*$/.test(before)) return NO_LAMBDAS
  }
  // P3: the > of -> where a - was read as a minus: (x: u32) -> u32 => ...
  if (source[pos] === '>' && source[pos - 1] === '-') return NO_LAMBDAS
  // P5: func where an expression is wanted
  if (/^func(?!\w)/.test(here)) return FUNC_NOT_A_VALUE
  // P6: export of a function inside a body or a test, where a } is expected
  if (EXPORT_FUNC.test(here) && expected.includes('"}"')) return EXPORT_IN_BODY
  return null
}
