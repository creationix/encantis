export function formatEncantis(source: string): string {
  const inBlockComment = new Uint8Array(source.length)
  const bracketPositions: number[] = []
  const bracketChars: string[] = []
  const templateStack: number[] = []
  // The line breaks inside a string or a template, each with where the text
  // it is in starts: the lines they begin are part of the literal, and are
  // left as they are written.
  const breaksInLiteral = new Map<number, number>()

  let i = 0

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
      while (i < source.length && source[i] !== '\n') i++
      continue
    }
    if (ch === '/' && source[i + 1] === '*') {
      inBlockComment[i] = 1; i++; inBlockComment[i] = 1; i++
      while (i < source.length && !(source[i] === '*' && source[i + 1] === '/')) { inBlockComment[i] = 1; i++ }
      if (i < source.length) { inBlockComment[i] = 1; i++; inBlockComment[i] = 1; i++ }
      continue
    }
    if (ch === '"' || ch === "'") { skipString(ch); continue }
    if ((ch === 'x' || ch === 'b') && source[i + 1] === '"') { i++; skipString('"'); continue }
    if (ch === '`') {
      i++
      if (scanTemplateContent()) templateStack.push(1)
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
      const closerOrigins = new Set<number>()
      for (const b of lb) {
        if (b.ch === '}' || b.ch === ')' || b.ch === ']') {
          const openerPos = matchMap.get(b.pos)
          if (openerPos !== undefined) {
            const openerLine = posToLine(openerPos)
            if (openerLine !== lineIdx) closerOrigins.add(openerLine)
          } else {
            closerOrigins.add(-(b.pos + 1))
          }
        }
      }
      depth = Math.max(0, depth - closerOrigins.size)
      lineDepths[lineIdx] = depth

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

  type TokKind = 'word' | 'num' | 'str' | 'op' | 'open' | 'close' | 'comma' | 'colon' | 'semi' | 'dot' | 'comment'
  // gap: for a comment after code, the spaces written before it
  interface Tok { kind: TokKind; text: string; gap?: number }

  const KEYWORDS = new Set([
    'if', 'elif', 'else', 'while', 'for', 'in', 'loop', 'match',
    'break', 'continue', 'return', 'when',
    'func', 'let', 'set', 'global', 'data', 'def', 'type', 'enum',
    'import', 'export', 'memory', 'inline', 'mut',
    'as', 'true', 'false', 'int', 'float', 'sizeof', 'comptime',
  ])

  const FOUR_OPS = new Set(['<<<=', '>>>='])
  const THREE_OPS = new Set(['<<<', '>>>', '<<=', '>>='])
  const TWO_OPS = new Set(['==', '!=', '<=', '>=', '+=', '-=', '*=', '/=', '%=', '^=', '|=', '&=', '<<', '>>', '->', '=>', '??', '||', '&&', '.*'])

  function tokenizeLine(line: string): Tok[] {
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
        while (j < line.length && /[a-zA-Z0-9_-]/.test(line[j])) j++
        // A ranged type is one word: u32#16, u32#n, and u32# before the
        // parenthesis of u32#(n + 1).
        if (line[j] === '#' && /^u(8|16|32|64|128|256|512)$/.test(line.slice(start, j)) && /[0-9a-z(]/.test(line[j + 1] ?? '')) {
          j++
          if (/[0-9]/.test(line[j])) while (j < line.length && /[0-9]/.test(line[j])) j++
          else if (line[j] !== '(') while (j < line.length && /[a-zA-Z0-9_-]/.test(line[j])) j++
        }
        tokens.push({ kind: 'word', text: line.slice(start, j) }); continue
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

      tokens.push({ kind: 'op', text: line[j] }); j++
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

  function formatTokens(tokens: Tok[]): string {
    if (tokens.length === 0) return ''
    let result = tokens[0].text
    // A * that is part of a type ([]*T): nothing follows it with a space
    const typeStars = new Set<number>()
    for (let k = 1; k < tokens.length; k++) {
      const L = tokens[k - 1], R = tokens[k], LL = tokens[k - 2] as Tok | undefined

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
      // Never space after colon
      if (L.kind === 'colon') { result += R.text; continue }

      // {} pair — no space inside empty braces
      if (R.kind === 'close' && R.text === '}' && L.kind === 'open' && (L.text === '{' || L.text === '${')) { result += R.text; continue }

      // ] followed by word/[/* — no space (type prefix: []u8, [][]u8, [*]u8,
      // []mut u8), but a keyword after an index is spaced (a[i] as u8, p[..i] when)
      if (L.kind === 'close' && L.text === ']' && (R.kind === 'word' || (R.kind === 'open' && R.text === '['))) {
        if (R.kind === 'word' && KEYWORDS.has(R.text) && R.text !== 'mut') { result += ' ' + R.text; continue }
        result += R.text; continue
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
      if (L.kind === 'op' && '&*-!~?'.includes(L.text) && isUnaryPosition(LL)) { result += R.text; continue }

      // Default: space
      result += ' ' + R.text
    }
    return result
  }

  // A line that starts with a binary operator goes on with the expression of
  // the line before, one level in: `| (p[4]:u64 << 24)`, `&& ok`, `?? 0`.
  // (A prefix -, !, ~, & or * starts a value, not a continuation.)
  const CONTINUES = /^(\|\|?|&&|\^|\+|\/(?![/*])|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=>|->|\.(?![.*]))(\s|$)/
  // So does a line after one that ends with an arrow or a binary operator
  // (func f() -> u32 =>, a +), at the same depth as that line.
  const ENDS_OPEN = /(^|\s)(=>|\|\|?|&&|\^|\+|-|\*|\/|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=)$/
  const codeOf = (line: string) => line.replace(/\s*\/\/.*$/, '').trim()
  const indentOf = (lineIdx: number, trimmed: string) => {
    let prev = lineIdx - 1
    while (prev >= 0 && codeOf(lines[prev]) === '') prev--
    const after = prev >= 0 && lineDepths[prev] === lineDepths[lineIdx] && ENDS_OPEN.test(codeOf(lines[prev]))
    return '  '.repeat(lineDepths[lineIdx] + (after || CONTINUES.test(trimmed) ? 1 : 0))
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
      const line = indentOf(lineIdx, trimmed) + formatTokens(tokenizeLine(trimmed))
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
    if (firstCharOffset < inBlockComment.length && inBlockComment[firstCharOffset]) {
      out.push(raw.trimEnd())
    } else if (trimmed.startsWith('#!')) {
      out.push(trimmed)
    } else {
      out.push(indentOf(lineIdx, trimmed) + formatTokens(tokenizeLine(trimmed)))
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
