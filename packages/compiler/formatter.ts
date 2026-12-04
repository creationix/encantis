import { grammar } from './encantis-grammar'
import { MAX_NESTING, nesting } from './parser'

const assertionSemantics = grammar.createSemantics().addOperation<void>('collectAssertions(offsets)', {
  AssertStmt(keyword, expr) {
    this.args.offsets.add(keyword.source.startIdx)
    expr.collectAssertions(this.args.offsets)
  },
  _nonterminal(...children) {
    for (const child of children) child.collectAssertions(this.args.offsets)
  },
  _iter(...children) {
    for (const child of children) child.collectAssertions(this.args.offsets)
  },
  _terminal() {},
})

// Formatting is synchronous in the language server. Bound both the size of
// a grammar probe and the total work across unrelated or broken blocks.
const MAX_ASSERTION_PROBE_CHARS = 2048
const ASSERTION_PROBE_BUDGET = 4096

function blockAssertionStarts(text: string): Set<number> | undefined {
  if (nesting(text, MAX_NESTING).over !== null) return undefined
  try {
    const match = grammar.match(text, 'TestBlock')
    if (match.failed()) return undefined
    const offsets = new Set<number>()
    assertionSemantics(match).collectAssertions(offsets)
    return offsets
  } catch (error) {
    if (!(error instanceof RangeError)) throw error
  }
}

export function formatEncantis(source: string): string {
  const inBlockComment = new Uint8Array(source.length)
  const bracketPositions: number[] = []
  const bracketChars: string[] = []
  const templateStack: number[] = []
  const previousCodeAt = new Map<number, number>()
  const comments: { start: number; end: number; removed: number }[] = []
  // The line breaks inside a string or a template, each with where the text
  // it is in starts: the lines they begin are part of the literal, and are
  // left as they are written.
  const breaksInLiteral = new Map<number, number>()

  let i = 0
  let previousCode = -1
  let removed = 0

  function recordComment(start: number) {
    removed += i - start - 1
    comments.push({ start, end: i, removed })
  }

  function skipString(q: string) {
    const start = i
    i++
    while (i < source.length && source[i] !== q) {
      if (source[i] === '\\') i++
      if (source[i] === '\n') breaksInLiteral.set(i, start)
      i++
    }
    if (i < source.length) i++
  }

  function scanTemplateContent(): boolean {
    const start = i
    while (i < source.length) {
      if (source[i] === '\\') { if (source[i + 1] === '\n') breaksInLiteral.set(i + 1, start); i += 2; continue }
      if (source[i] === '\n') breaksInLiteral.set(i, start)
      if (source[i] === '`') { i++; return false }
      if (source[i] === '$' && i + 1 < source.length && source[i + 1] === '{') {
        i++
        bracketPositions.push(i)
        bracketChars.push('{')
        i++
        return true
      }
      i++
    }
    return false
  }

  while (i < source.length) {
    const ch = source[i]
    if (ch === '/' && source[i + 1] === '/') {
      const start = i
      while (i < source.length && source[i] !== '\n') i++
      recordComment(start)
      continue
    }
    if (ch === '/' && source[i + 1] === '*') {
      const start = i
      inBlockComment[i] = 1; i++; inBlockComment[i] = 1; i++
      while (i < source.length && !(source[i] === '*' && source[i + 1] === '/')) { inBlockComment[i] = 1; i++ }
      if (i < source.length) {
        inBlockComment[i] = 1; i++; inBlockComment[i] = 1; i++
        recordComment(start)
      }
      continue
    }
    if ((ch === 'a' && source.startsWith('assert', i)) || (ch === 'd' && source.startsWith('data', i)) ||
      (ch === '*' && source[previousCode] === '.')) {
      previousCodeAt.set(i, previousCode)
    }
    if (ch !== ' ' && ch !== '\t' && ch !== '\n' && ch !== '\r') previousCode = i
    if (ch === '"' || ch === "'") {
      skipString(ch)
      previousCode = i - 1
      continue
    }
    if ((ch === 'x' || ch === 'b') && source[i + 1] === '"') {
      i++; skipString('"')
      previousCode = i - 1
      continue
    }
    if (ch === '`') {
      i++
      if (scanTemplateContent()) templateStack.push(1)
      previousCode = i - 1
      continue
    }
    if (ch === '{' || ch === '(' || ch === '[') {
      bracketPositions.push(i)
      bracketChars.push(ch)
      if (ch === '{' && templateStack.length > 0) templateStack[templateStack.length - 1]++
      i++
      continue
    }
    if (ch === '}' || ch === ')' || ch === ']') {
      bracketPositions.push(i)
      bracketChars.push(ch)
      if (ch === '}' && templateStack.length > 0) {
        const top = templateStack.length - 1
        templateStack[top]--
        if (templateStack[top] === 0) {
          templateStack.pop()
          i++
          if (scanTemplateContent()) templateStack.push(1)
          previousCode = i - 1
          continue
        }
      }
      i++
      continue
    }
    i++
  }

  const lines = source.split('\n')
  const lineStarts: number[] = [0]
  for (let j = 0; j < source.length; j++) {
    if (source[j] === '\n') lineStarts.push(j + 1)
  }
  function posToLine(pos: number): number {
    let lo = 0, hi = lineStarts.length - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (lineStarts[mid] <= pos) lo = mid; else hi = mid - 1
    }
    return lo
  }

  const MATCH: Record<string, string> = { '}': '{', ')': '(', ']': '[' }
  const matchMap = new Map<number, number>()
  const stacks: Record<string, number[]> = { '{': [], '(': [], '[': [] }
  for (let j = 0; j < bracketPositions.length; j++) {
    const pos = bracketPositions[j]
    const ch = bracketChars[j]
    if (ch === '{' || ch === '(' || ch === '[') {
      stacks[ch].push(pos)
    } else {
      const stack = stacks[MATCH[ch]]
      if (stack.length > 0) {
        const openerPos = stack.pop()!
        matchMap.set(openerPos, pos)
        matchMap.set(pos, openerPos)
      }
    }
  }

  const bracketsByLine = new Map<number, { pos: number; ch: string }[]>()
  for (let j = 0; j < bracketPositions.length; j++) {
    const lineNum = posToLine(bracketPositions[j])
    let list = bracketsByLine.get(lineNum)
    if (!list) { list = []; bracketsByLine.set(lineNum, list) }
    list.push({ pos: bracketPositions[j], ch: bracketChars[j] })
  }

  const lineDepths = new Int32Array(lines.length)
  let depth = 0

  for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
    const lb = bracketsByLine.get(lineIdx)
    if (lb) {
      // The closers the line starts with take it out a level; one after
      // other code (`e: i32)`) only takes out the lines after it.
      const closerOrigins = new Set<number>()
      const leadingOrigins = new Set<number>()
      let leading = true
      let at = lineStarts[lineIdx]
      for (const b of lb) {
        if (leading && !/^[\s\])}]*$/.test(source.slice(at, b.pos))) leading = false
        at = b.pos
        if (b.ch === '}' || b.ch === ')' || b.ch === ']') {
          const openerPos = matchMap.get(b.pos)
          let origin: number | undefined = -(b.pos + 1)
          if (openerPos !== undefined) {
            const openerLine = posToLine(openerPos)
            origin = openerLine !== lineIdx ? openerLine : undefined
          }
          if (origin !== undefined) {
            closerOrigins.add(origin)
            if (leading) leadingOrigins.add(origin)
          }
        } else leading = false
      }
      lineDepths[lineIdx] = Math.max(0, depth - leadingOrigins.size)
      depth = Math.max(0, depth - closerOrigins.size)

      const openerTargets = new Set<number>()
      for (const b of lb) {
        if (b.ch === '{' || b.ch === '(' || b.ch === '[') {
          const closerPos = matchMap.get(b.pos)
          if (closerPos !== undefined) {
            const closerLine = posToLine(closerPos)
            if (closerLine !== lineIdx) openerTargets.add(closerLine)
          } else {
            openerTargets.add(-(b.pos + 1))
          }
        }
      }
      depth += openerTargets.size
    } else {
      lineDepths[lineIdx] = depth
    }
  }

  // The line of the innermost bracket open where each line starts (-1 for
  // none): what is inside it, and the line its closer starts, go on at that
  // line's indentation.
  const enclosingLine = new Int32Array(lines.length).fill(-1)
  {
    const open: number[] = []
    let b = 0
    for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
      while (b < bracketPositions.length && bracketPositions[b] < lineStarts[lineIdx]) {
        const ch = bracketChars[b]
        if (ch === '{' || ch === '(' || ch === '[') open.push(bracketPositions[b])
        else if (open.length > 0 && matchMap.get(bracketPositions[b]) === open.at(-1)) open.pop()
        b++
      }
      if (open.length > 0) enclosingLine[lineIdx] = posToLine(open.at(-1)!)
    }
  }

  // `assert` is also an identifier. A successful probe covers all the
  // assertions in its block, including nested statements. The formatter
  // visits them in source order.
  let nextBracket = 0
  const openBrackets: number[] = []
  const failedProbes = new Set<number>()
  let probeBudget = ASSERTION_PROBE_BUDGET
  let parsedBlock: { start: number; end: number; assertions: Set<number> } | undefined

  // Comments are whitespace in the grammar. Replace them with one space
  // for probes, so a long comment cannot hide an otherwise tiny block.
  let probeSource: string | undefined
  function probeOffset(position: number): number {
    let lo = 0, hi = comments.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if (comments[mid].end <= position) lo = mid + 1
      else hi = mid
    }
    return position - (comments[lo - 1]?.removed ?? 0)
  }

  function sourceForProbe(): string {
    if (probeSource !== undefined) return probeSource
    let lastEnd = 0
    const parts: string[] = []
    for (const { start, end } of comments) {
      parts.push(source.slice(lastEnd, start), ' ')
      lastEnd = end
    }
    probeSource = parts.join('') + source.slice(lastEnd)
    return probeSource
  }

  function assertionFromContext(position: number): boolean | undefined {
    // At statement depth a finished expression cannot take a juxtaposed
    // identifier. An operand after an infix operator or a keyword such as
    // return can still use `assert` as an ordinary name.
    let previous = previousCodeAt.get(position)
    let afterAssert = false
    while (previous !== undefined && previous >= 0) {
      const ch = source[previous]
      if ('{)}]"\'`'.includes(ch) || (ch === '*' && previousCodeAt.has(previous))) return !afterAssert
      if ('.=+-*/%<>!~&|^,:#'.includes(ch) || (ch === '?' && source[previous - 1] === '?')) return afterAssert
      if (!/[a-zA-Z0-9_]/.test(ch)) return undefined
      let start = previous
      while (start > 0 && /[a-zA-Z0-9_]/.test(source[start - 1])) start--
      const word = source.slice(start, previous + 1)
      if (word === 'assert') {
        // Adjacent `assert`s alternate between a keyword and its operand,
        // starting with the role the first one takes in this context.
        afterAssert = !afterAssert
        previous = previousCodeAt.get(start)
        continue
      }
      if (word === 'data') {
        // `sizeof data` is a completed expression even though `data` by
        // itself can introduce a declaration in a test.
        const prefix = previousCodeAt.get(start)
        if (prefix !== undefined && source.slice(prefix - 5, prefix + 1) === 'sizeof'
          && !/[a-zA-Z0-9_]/.test(source[prefix - 6] ?? '')) return !afterAssert
        return undefined
      }
      if (word === 'break' || word === 'continue' || word === 'true' || word === 'false') return !afterAssert
      if (KEYWORDS.has(word) || word === 'defer') return afterAssert
      if (/^[a-zA-Z0-9_]/.test(word)) return !afterAssert
      return undefined
    }
  }

  function isAssertionAt(position: number): boolean | undefined {
    const previous = previousCodeAt.get(position)
    // The right of a match or body arrow expects an expression (or a
    // block), even though an enclosing match arm list is not a TestBlock.
    if (previous !== undefined && source[previous] === '>' && source[previous - 1] === '=') return false
    const probePosition = probeOffset(position)
    if (parsedBlock && position < parsedBlock.end) return parsedBlock.assertions.has(probePosition - parsedBlock.start)
    while (nextBracket < bracketPositions.length && bracketPositions[nextBracket] < position) {
      const bracket = bracketChars[nextBracket]
      const bracketPosition = bracketPositions[nextBracket]
      if (bracket === '{' || bracket === '(' || bracket === '[') openBrackets.push(bracketPosition)
      else if (matchMap.get(bracketPosition) === openBrackets.at(-1)) openBrackets.pop()
      nextBracket++
    }
    const start = openBrackets.at(-1)
    if (start === undefined) return false
    const end = matchMap.get(start)
    if (end === undefined || failedProbes.has(start)) return undefined
    if (source[start] !== '{' || source[start - 1] === '$') return false

    // At statement depth neither the opening brace nor a complete
    // parenthesized expression can take an identifier as a continuation.
    if (previous === start || (previous !== undefined && ')}'.includes(source[previous]) &&
      (matchMap.get(previous) ?? -1) > start)) return true

    const length = probeOffset(end) - probeOffset(start) + 1
    if (length > MAX_ASSERTION_PROBE_CHARS || length > probeBudget) return assertionFromContext(position)
    for (const opener of openBrackets) {
      if (source[opener] !== '{' || source[opener - 1] === '$' || failedProbes.has(opener)) continue
      const closer = matchMap.get(opener)
      if (closer === undefined) continue
      const probeStart = probeOffset(opener)
      const probeEnd = probeOffset(closer) + 1
      const size = probeEnd - probeStart
      if (size > MAX_ASSERTION_PROBE_CHARS || size > probeBudget) continue
      probeBudget -= size
      const assertions = blockAssertionStarts(sourceForProbe().slice(probeStart, probeEnd))
      if (assertions) {
        parsedBlock = { start: probeStart, end: closer, assertions }
        return assertions.has(probePosition - probeStart)
      }
      failedProbes.add(opener)
    }
  }

  type TokKind = 'word' | 'num' | 'str' | 'op' | 'open' | 'close' | 'comma' | 'colon' | 'semi' | 'dot' | 'comment'
  // gap: for a comment after code, the spaces written before it
  interface Tok { kind: TokKind; text: string; gap?: number; assertPosition?: number; operatorIndex?: number }

  // Words a declared name follows; input, output and variant start the editor's labels
  const DECLARES = new Set(['let', 'def', 'data', 'global', 'comptime', 'input', 'output', 'variant'])

  const KEYWORDS = new Set([
    'if', 'elif', 'else', 'while', 'for', 'in', 'loop', 'match',
    'break', 'continue', 'return', 'when',
    'func', 'let', 'set', 'global', 'data', 'def', 'type', 'enum',
    'import', 'export', 'memory', 'mut',
    'as', 'true', 'false', 'int', 'float', 'sizeof', 'comptime',
  ])

  const FOUR_OPS = new Set(['<<<=', '>>>='])
  const THREE_OPS = new Set(['<<<', '>>>', '<<=', '>>='])
  const TWO_OPS = new Set(['==', '!=', '<=', '>=', '+=', '-=', '*=', '/=', '%=', '^=', '|=', '&=', '<<', '>>', '->', '=>', '??', '||', '&&', '.*'])

  function tokenizeLine(line: string, lineStart: number, resumeBlockComments: boolean): Tok[] {
    const tokens: Tok[] = []
    let j = 0

    function scanString(q: string) {
      const start = j; j++
      while (j < line.length && line[j] !== q) {
        if (line[j] === '\\') j++
        j++
      }
      if (j < line.length) j++
      tokens.push({ kind: 'str', text: line.slice(start, j) })
    }

    while (j < line.length) {
      if (line[j] === ' ' || line[j] === '\t') { j++; continue }

      if (line[j] === '/' && line[j + 1] === '/') {
        tokens.push({ kind: 'comment', text: line.slice(j), gap: j - line.slice(0, j).trimEnd().length }); break
      }
      if (line[j] === '/' && line[j + 1] === '*') {
        const end = line.indexOf('*/', j + 2)
        if (end !== -1 && resumeBlockComments) {
          tokens.push({ kind: 'comment', text: line.slice(j, end + 2) }); j = end + 2; continue
        }
        tokens.push({ kind: 'comment', text: line.slice(j) }); break
      }
      if (line[j] === '"' || line[j] === "'") { scanString(line[j]); continue }
      // x"48 65" (hex bytes) and b"SGk=" (base64): the prefix is part of the string
      if ((line[j] === 'x' || line[j] === 'b') && line[j + 1] === '"') {
        const start = j; j += 2
        while (j < line.length && line[j] !== '"') j++
        if (j < line.length) j++
        tokens.push({ kind: 'str', text: line.slice(start, j) }); continue
      }
      if (line[j] === '`') {
        const start = j; j++
        while (j < line.length && line[j] !== '`') {
          if (line[j] === '\\') { j += 2; continue }
          if (line[j] === '$' && line[j + 1] === '{') {
            j += 2
            let braces = 1
            while (j < line.length && braces > 0) {
              if (line[j] === '"' || line[j] === "'") {
                const q = line[j]; j++
                while (j < line.length && line[j] !== q) { if (line[j] === '\\') j++; j++ }
                if (j < line.length) j++; continue
              }
              if (line[j] === '{') braces++
              else if (line[j] === '}') braces--
              if (braces > 0) j++
            }
            if (j < line.length) j++
            continue
          }
          j++
        }
        if (j < line.length) j++
        tokens.push({ kind: 'str', text: line.slice(start, j) }); continue
      }

      if (line[j] === '(') {
        tokens.push({ kind: 'open', text: '(' }); j++; continue
      }
      if (line[j] === '[') {
        const rest = line.slice(j + 1)
        const m = rest.match(/^([0-9?!_]+(?:x[0-9?!_]+)*|\*)\]/)
        if (m) {
          tokens.push({ kind: 'open', text: '[' })
          tokens.push({ kind: 'num', text: m[1] })
          tokens.push({ kind: 'close', text: ']' })
          j += 1 + m[0].length; continue
        }
        tokens.push({ kind: 'open', text: '[' }); j++; continue
      }
      if (line[j] === '{') {
        tokens.push({ kind: 'open', text: '{' }); j++; continue
      }
      if (line[j] === ')' || line[j] === ']') {
        tokens.push({ kind: 'close', text: line[j] }); j++; continue
      }
      if (line[j] === '}') {
        tokens.push({ kind: 'close', text: '}' }); j++; continue
      }

      if (line[j] === ',') { tokens.push({ kind: 'comma', text: ',' }); j++; continue }
      if (line[j] === ';') { tokens.push({ kind: 'semi', text: ';' }); j++; continue }
      if (line[j] === ':') { tokens.push({ kind: 'colon', text: ':' }); j++; continue }
      if (line[j] === '.' && line[j + 1] !== '*') { tokens.push({ kind: 'dot', text: '.' }); j++; continue }

      if (/[a-zA-Z_]/.test(line[j])) {
        const start = j
        while (j < line.length && /[a-zA-Z0-9_]/.test(line[j])) j++
        // A ranged type is one word: u32#16, u32#n, and u32# before the
        // parenthesis of u32#(n + 1).
        if (line[j] === '#' && /^u(8|16|32|64|128|256|512)$/.test(line.slice(start, j)) && /[0-9a-z(]/.test(line[j + 1] ?? '')) {
          j++
          if (/[0-9]/.test(line[j])) while (j < line.length && /[0-9]/.test(line[j])) j++
          else if (line[j] !== '(') while (j < line.length && /[a-zA-Z0-9_]/.test(line[j])) j++
        }
        const text = line.slice(start, j)
        tokens.push({ kind: 'word', text, assertPosition: text === 'assert' ? lineStart + start : undefined })
        continue
      }
      // A number is a run of letters and digits: 0x1F, 0b101, 0o17, 0d1B, 42,
      // and the 2x3 of an array's dimensions. A decimal one goes on past a
      // point only to the digits of a fraction (3.14, 1.0e-12): `0..0x1F`
      // is 0, the two points of a range, and 0x1F, and `t.0.len` a member.
      if (/[0-9]/.test(line[j])) {
        const start = j
        const run = () => { while (j < line.length && /[0-9a-zA-Z_]/.test(line[j])) j++ }
        run()
        if (line[j] === '.' && /[0-9]/.test(line[j + 1] ?? '') && /^[0-9_]+$/.test(line.slice(start, j))) {
          j++; run()
          if (/[eE]$/.test(line.slice(start, j)) && (line[j] === '+' || line[j] === '-') && /[0-9]/.test(line[j + 1] ?? '')) {
            j++; run()
          }
        }
        tokens.push({ kind: 'num', text: line.slice(start, j) }); continue
      }

      const c4 = line.slice(j, j + 4)
      if (FOUR_OPS.has(c4)) { tokens.push({ kind: 'op', text: c4 }); j += 4; continue }
      const c3 = line.slice(j, j + 3)
      if (THREE_OPS.has(c3)) { tokens.push({ kind: 'op', text: c3 }); j += 3; continue }
      const c2 = line.slice(j, j + 2)
      if (TWO_OPS.has(c2)) { tokens.push({ kind: 'op', text: c2 }); j += 2; continue }

      tokens.push({ kind: 'op', text: line[j], operatorIndex: j }); j++
    }
    return tokens
  }

  // A point comes before an operator only as the end of `..`, where a value
  // begins: `p[0..-1]`.
  function isUnaryPosition(prev: Tok | undefined): boolean {
    if (!prev) return true
    return prev.kind === 'open' || prev.kind === 'comma' || prev.kind === 'colon'
      || prev.kind === 'semi' || prev.kind === 'op' || prev.kind === 'dot'
      || (prev.kind === 'word' && KEYWORDS.has(prev.text))
  }

  // Whether the ] at k ends a type's brackets ([]u8, [*]T, [4]T) rather than
  // an index (a[i]): its [ does not follow a value.
  function closesTypeBrackets(tokens: Tok[], k: number): boolean {
    let depth = 0
    for (let i = k; i >= 0; i--) {
      const t = tokens[i]
      if (t.kind === 'close') depth++
      else if (t.kind === 'open' && --depth === 0) {
        if (t.text !== '[') return false
        const before = tokens[i - 1]
        if (!before) return true
        if (before.kind === 'num' || before.kind === 'str' || (before.kind === 'close' && !closesTypeBrackets(tokens, i - 1))) return false
        return !(before.kind === 'word' && !KEYWORDS.has(before.text))
      }
    }
    return false
  }

  // Whether the name at i, followed by a colon, is declared or named there:
  // it starts the line, a list's item, or a declaration (let, def, data, global, comptime)
  function declaresName(tokens: Tok[], i: number): boolean {
    const name = tokens[i]
    if (name?.kind !== 'word' || KEYWORDS.has(name.text)) return false
    const before = previousCodeToken(tokens, i - 1)
    if (!before) return true
    if (before.kind === 'comma' || (before.kind === 'open' && before.text === '(')) return true
    return before.kind === 'word' && DECLARES.has(before.text)
  }

  function previousCodeToken(tokens: Tok[], index: number): Tok | undefined {
    while (tokens[index]?.kind === 'comment') index--
    return tokens[index]
  }

  function formatTokens(tokens: Tok[], line: string, resumeBlockComments: boolean, checkAssertions = true): { text: string; hasAssertion: boolean; unknownAssertion: boolean } {
    let result = tokens[0]?.text ?? ''
    let hasAssertion = false
    let unknownAssertion = false
    // A * that is part of a type ([]*T): nothing follows it with a space
    const typeStars = new Set<number>()
    for (let k = 1; k < tokens.length; k++) {
      const L = tokens[k - 1], R = tokens[k]

      // A comment after code keeps the spaces written before it (its column)
      if (R.kind === 'comment' && R.gap !== undefined) { result += ' '.repeat(Math.max(1, R.gap)) + R.text; continue }
      // After a type's brackets, * is a pointer type ([]*[!]u8), not a product
      if (R.kind === 'op' && R.text === '*' && L.kind === 'close' && L.text === ']' && closesTypeBrackets(tokens, k - 1)) {
        typeStars.add(k); result += R.text; continue
      }
      if (typeStars.has(k - 1)) { result += R.text; continue }

      // Never space before
      if (R.kind === 'comma' || R.kind === 'semi') { result += R.text; continue }
      if (R.kind === 'close' && R.text !== '}') { result += R.text; continue }
      if (R.kind === 'dot') { result += R.text; continue }
      if (R.kind === 'colon') { result += R.text; continue }
      if (R.kind === 'op' && R.text === '.*') { result += R.text; continue }

      // Never space after
      if (L.kind === 'open' && L.text !== '{' && L.text !== '${') { result += R.text; continue }
      if (L.kind === 'dot') { result += R.text; continue }
      // A colon after a name that a declaration or a list starts declares or
      // names it, and takes a space: x: u32, let n: i64, P(n: 8). Any other
      // colon types a value and is followed directly: 3:u32, a[i]:i64, y = x:u32
      if (L.kind === 'colon') {
        result += (declaresName(tokens, k - 2) ? ' ' : '') + R.text
        continue
      }

      // {} pair — no space inside empty braces
      if (R.kind === 'close' && R.text === '}' && L.kind === 'open' && (L.text === '{' || L.text === '${')) { result += R.text; continue }

      // ] followed by word/[/* — no space (type prefix: []u8, [][]u8, [*]u8,
      // []mut u8), but a keyword after an index is spaced (a[i] as u8, p[..i] when)
      if (L.kind === 'close' && L.text === ']' && (R.kind === 'word' || (R.kind === 'open' && R.text === '['))) {
        if (R.kind === 'word' && KEYWORDS.has(R.text) && R.text !== 'mut') { result += ' ' + R.text; continue }
        result += R.text; continue
      }

      // defer, and an assert that starts a statement, are keywords: a ( or [
      // after one starts its operand (assert (x + 1) == 3), not a call. Where
      // that cannot be told, the space is kept as it is written.
      if (R.kind === 'open' && (R.text === '(' || R.text === '[') && L.kind === 'word' && (L.text === 'defer' || L.text === 'assert')) {
        const position = L.assertPosition
        const keyword = L.text === 'defer' || position === undefined ? L.text === 'defer'
          : checkAssertions ? isAssertionAt(position) ?? /\s/.test(source[position + 6] ?? '') : /\s/.test(source[position + 6] ?? '')
        if (keyword) { result += ' ' + R.text; continue }
      }

      // word( — no space for function calls, space for keywords
      if (R.kind === 'open' && R.text === '(' && L.kind === 'word') {
        // sizeof(T) is written as a call
        if (KEYWORDS.has(L.text) && L.text !== 'sizeof') { result += ' ' + R.text; continue }
        result += R.text; continue
      }
      // )( or close[ — no space (chained calls/indexing)
      if (R.kind === 'open' && (R.text === '(' || R.text === '[') && L.kind === 'close') { result += R.text; continue }
      // word[ — no space (indexing)
      if (R.kind === 'open' && R.text === '[' && L.kind === 'word' && !KEYWORDS.has(L.text)) { result += R.text; continue }
      // num[ — no space
      if (R.kind === 'open' && R.text === '[' && L.kind === 'num') { result += R.text; continue }
      // str[ — no space (for string indexing if it exists)
      if (R.kind === 'open' && R.text === '[' && L.kind === 'str') { result += R.text; continue }

      // A lone ? starts an optional type (?[]u8): nothing follows it with a
      // space, and in a type prefix it follows its ] directly ([]?[]u8)
      if (L.kind === 'op' && L.text === '?') { result += R.text; continue }
      if (R.kind === 'op' && R.text === '?' && L.kind === 'close' && L.text === ']') { result += R.text; continue }

      // Unary operators: no space after
      if (L.kind === 'op' && '&*-!~?'.includes(L.text)) {
        const previous = previousCodeToken(tokens, k - 2)
        const position = previous?.assertPosition
        if (checkAssertions && position !== undefined && R.kind !== 'comment' && '&-!~'.includes(L.text)) {
          // ! and ~ have no infix form. A grammar probe is only needed for
          // them when it determines whether to resume after a block comment.
          const assertion = !resumeBlockComments && (L.text === '!' || L.text === '~') ? true : isAssertionAt(position)
          hasAssertion ||= assertion === true
          if (assertion === undefined) {
            unknownAssertion = true
            const start = L.operatorIndex! + 1
            let end = start
            while (line[end] === ' ' || line[end] === '\t') end++
            result += line.slice(start, end) + R.text
            continue
          }
          if (assertion && !TWO_OPS.has(L.text + R.text[0])) { result += R.text; continue }
        }
        if (isUnaryPosition(previous) && !TWO_OPS.has(L.text + R.text[0])) { result += R.text; continue }
      }

      // Default: space
      result += ' ' + R.text
    }
    return { text: result, hasAssertion, unknownAssertion }
  }

  function formatLineTokens(line: string, start: number, leadingBlockComment = false): string | undefined {
    const resumeBlockComments = line.includes('/*') && line.includes('assert')
    const formatted = formatTokens(tokenizeLine(line, start, resumeBlockComments), line, resumeBlockComments)
    if (!resumeBlockComments || formatted.hasAssertion) return formatted.text
    if (formatted.unknownAssertion) return line
    // Keep the usual handling of comments on lines without an assertion.
    if (!leadingBlockComment) return formatTokens(tokenizeLine(line, start, false), line, false, false).text
  }

  // A line that starts with a binary operator goes on with the expression of
  // the line before, one level in: `| (p[4]:u64 << 24)`, `&& ok`, `?? 0`.
  // (A prefix -, !, ~, & or * starts a value, not a continuation.)
  const CONTINUES = /^(\|\|?|&&|\^|\+|\/(?![/*])|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=>|->|\.(?![.*]))(\s|$)/
  // So does a line after one that ends with an arrow or a binary operator
  // (func f() -> u32 =>, a +), at the same depth as that line.
  const ENDS_OPEN = /(^|\s)(=>|\|\|?|&&|\^|\+|-|\*|\/|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=)$/
  const codeOf = (line: string) => line.replace(/\s*\/\/.*$/, '').trim()
  // The levels each line is in beyond its depth, as a continuation: what is
  // inside a bracket opened on a continued line keeps them (an arrow body
  // that is an if on several lines), and so does an elif or else after it.
  const extraLevels = new Int32Array(lines.length)
  const indentOf = (lineIdx: number, trimmed: string) => {
    let prev = lineIdx - 1
    while (prev >= 0 && codeOf(lines[prev]) === '') prev--
    const enclosing = enclosingLine[lineIdx]
    let extra = enclosing >= 0 ? extraLevels[enclosing] : 0
    if (!/^[\])}]/.test(trimmed)) {
      // (p.* is a dereference, not a product)
      const before = prev >= 0 ? codeOf(lines[prev]) : ''
      const sameDepth = prev >= 0 && lineDepths[prev] === lineDepths[lineIdx]
      if (sameDepth && /^(elif|else)\b/.test(trimmed)) extra = Math.max(extra, extraLevels[prev])
      else if ((sameDepth && ENDS_OPEN.test(before) && !/\.\s*\*$/.test(before)) || CONTINUES.test(trimmed)) extra++
    }
    extraLevels[lineIdx] = extra
    return '  '.repeat(lineDepths[lineIdx] + extra)
  }

  const out: string[] = []
  let prevBlank = false
  let offset = 0

  for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
    const raw = lines[lineIdx]
    // A line a string or a template goes on into is its text, spaces and
    // blank lines too.
    if (breaksInLiteral.has(offset - 1)) {
      out.push(raw)
      prevBlank = false
      offset += raw.length + 1
      continue
    }
    // One whose end a literal goes on past is formatted up to the literal,
    // which keeps the spaces it ends with; where that cannot be (the text
    // after the end of a template's ${...}), the line is left as it is.
    const literal = breaksInLiteral.get(offset + raw.length)
    const trimmed = literal !== undefined ? raw.trimStart() : raw.trim()
    if (literal !== undefined) {
      const start = offset + raw.length - trimmed.length
      const formatted = inBlockComment[start] ? undefined : formatLineTokens(trimmed, start)
      const line = formatted === undefined ? raw : indentOf(lineIdx, trimmed) + formatted
      out.push(line.endsWith(source.slice(literal, offset + raw.length)) ? line : raw)
      prevBlank = false
      offset += raw.length + 1
      continue
    }
    if (trimmed === '') {
      if (!prevBlank && out.length > 0) out.push('')
      prevBlank = true
      offset += raw.length + 1
      continue
    }
    prevBlank = false

    const firstCharOffset = offset + raw.indexOf(trimmed)
    const leadingCommentEnd = trimmed.startsWith('/*') ? trimmed.indexOf('*/', 2) : -1
    const assertionAfterComment = leadingCommentEnd !== -1 && trimmed.includes('assert', leadingCommentEnd + 2)
    if (inBlockComment[firstCharOffset]) {
      const formatted = assertionAfterComment ? formatLineTokens(trimmed, firstCharOffset, true) : undefined
      out.push(formatted === undefined ? raw.trimEnd() : '  '.repeat(lineDepths[lineIdx]) + formatted)
    } else if (trimmed.startsWith('#!')) {
      out.push(trimmed)
    } else {
      out.push(indentOf(lineIdx, trimmed) + formatLineTokens(trimmed, firstCharOffset))
    }
    offset += raw.length + 1
  }

  while (out.length > 0 && out[out.length - 1] === '') out.pop()
  out.push('')
  return out.join('\n')
}

export function formatLine(line: string): string {
  return formatEncantis(line + '\n').trimEnd()
}
