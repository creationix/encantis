// Where each instruction of a program's WAT comes from in its source, for a
// source map (packages/cli/src/sourcemap.ts).
//
// Codegen is run twice for a build with a map: as always, for the code, and
// with marks (programToWat's `marks`), for a text that is only read here. So
// a mark never changes the code. A mark is blank space inside the closing
// parenthesis of an instruction, which what reads the text in codegen steps
// over, as over any space:
//
//   (i32.div_s (local.get $a) (local.get $b)<mark>)
//
// An instruction without a mark is its parent's: an operand belongs to the
// statement or the operator that reads it, unless it has a mark of its own.

import type * as AST from './ast'
import { LineMap } from './position'

// A place in a module's source. A statement's (or a condition's) is where
// the instructions in it are that are no call, test or trap of their own.
export interface Mark {
  path: string
  offset: number
  // The place is the first character after `offset` that is no space,
  // comment or dot: the operator after a left operand, the name after `a.`
  after: boolean
  statement: boolean
}

export const MARK_START = '\u2008'
const DIGIT = 0x2000 // U+2000 to U+2007 are the digits 0 to 7
const MARK = /\u2008([\u2000-\u2007]+)/y

// The marks of a program, filled by codegen. `path` is the module whose code
// is being written.
export class Marks {
  readonly list: Mark[] = []
  path = ''
  private readonly known = new Map<string, number>()

  // The mark of a node, `statement` where it is a statement or a condition.
  // Its offset is its own module's: `originalOffset` takes an instance's
  // private offset to its generic's.
  of(node: AST.Expr | AST.Statement | AST.Declaration | AST.ImportItem | AST.ElifBranch, statement: boolean, originalOffset: (offset: number) => number): number {
    const before = statement ? null : leftOf(node as AST.Expr)
    const at = before ? before.span.end : node.kind === 'CastExpr' && !statement ? node.opSpan.start : node.span.start
    const mark: Mark = { path: this.path, offset: originalOffset(at), after: before !== null, statement }
    const key = `${mark.offset}|${mark.after}|${statement}|${mark.path}`
    const known = this.known.get(key) ?? this.list.push(mark) - 1
    this.known.set(key, known)
    return known
  }
}

// What an expression's own operator or name comes after in the source
function leftOf(expr: AST.Expr): AST.Expr | null {
  switch (expr.kind) {
    case 'BinaryExpr':
      return expr.left
    case 'MemberExpr':
    case 'IndexExpr':
    case 'SliceExpr':
      return expr.object
    case 'CallExpr':
      return expr.callee.kind === 'MemberExpr' ? expr.callee.object : null
    default:
      return null
  }
}

// `wat` with mark `n` on each of its outermost instructions. An expression's
// is put on those with no mark yet, and not on a plain read or constant,
// which codegen knows by its text; a statement's is put on every one, around
// any mark of the expression the instruction is.
export function putMark(wat: string, n: number, statement: boolean): string {
  const mark = MARK_START + [...n.toString(8)].map((d) => String.fromCharCode(DIGIT + Number(d))).join('')
  let out = ''
  let copied = 0
  let depth = 0
  let leaf = true
  for (let i = 0; i < wat.length; i++) {
    const c = wat[i]
    if (c === '(') {
      leaf = ++depth === 1
    } else if (c === ')' && --depth === 0) {
      const last = wat.charCodeAt(i - 1)
      const marked = last >= DIGIT && last < DIGIT + 8
      if (statement || !(leaf || marked)) {
        out += wat.slice(copied, i) + mark
        copied = i
      }
    }
  }
  return out + wat.slice(copied)
}

// An instruction of a function's WAT: its name and what is written after it
// (`local.get $x`), and the marks that hold for it, innermost first.
export interface WatInstruction {
  text: string
  marks: number[]
  at: number // Where it starts in the WAT, at its name
}

export interface WatFunction {
  name: string
  at: number // Where its name is in the WAT
  mark: number | null // Where it is declared
  instructions: WatInstruction[]
}

const TOKEN = /[()]|"(?:[^"\\]|\\.)*"|[^\s()";]+/y
const SPACE = /(?:[\t-\r ]|;;[^\n]*|\(;[\s\S]*?;\))+/y

// What in a function is no instruction: its declarations (and the export wabt
// writes in it) and an if's arms
const NOT_CODE = new Set(['param', 'result', 'local', 'type', 'export', 'then', 'else'])

// What holds instructions, after a name of its own where it has one
const HOLDS_CODE = new Set(['func', 'then', 'else', 'block', 'loop'])

// An instruction written without parentheses: `drop`, `i32.add`, and not
// what one is given, such as `offset=4` or `nan`
const BARE = /^(?:[a-z]\w*\.[\w.]+|drop|nop|return|select|unreachable)$/

// The functions of a module's WAT, each with its instructions in the order
// wasm has them: folded, an instruction comes after its operands, and an
// if, a block or a loop before what is in it. `else` and `end` are left out.
// `splice` is the label of a block that is none (codegen's unsplice).
export function watFunctions(wat: string, splice: string): WatFunction[] {
  const functions: WatFunction[] = []
  let current: { marks: { parent: number; own: number[] }[]; name: string; at: number; texts: { text: string; node: number; at: number }[] } | null = null
  const open: { head: string; text: string; code: boolean; node: number; at: number; placed: boolean; bare?: { text: string } }[] = []
  const place = (item: (typeof open)[number]) => {
    if (!item.code || item.placed || !current) return
    item.placed = true
    if (item.head !== 'block' || !item.text.startsWith(`block ${splice}`)) current.texts.push({ text: item.text, node: item.node, at: item.at })
  }
  for (let at = 0; at < wat.length; ) {
    MARK.lastIndex = at
    const mark = MARK.exec(wat)
    if (mark) {
      const n = Number.parseInt([...mark[1]].map((c) => c.charCodeAt(0) - DIGIT).join(''), 8)
      const node = open.at(-1)?.node
      if (current && node !== undefined) current.marks[node].own.push(n)
      at = MARK.lastIndex
      continue
    }
    SPACE.lastIndex = at
    if (SPACE.test(wat)) {
      at = SPACE.lastIndex
      continue
    }
    TOKEN.lastIndex = at
    const token = TOKEN.exec(wat)?.[0]
    if (token === undefined) throw new Error(`unreadable WAT at ${at}: ${wat.slice(at, at + 20)}`)
    at = TOKEN.lastIndex
    const top = open.at(-1)
    if (token === '(') {
      open.push({ head: '', text: '', code: false, node: -1, at, placed: false })
    } else if (token === ')') {
      const closed = open.pop()
      if (!closed) throw new Error('unbalanced WAT')
      place(closed)
      if (closed.head === 'func' && current && open.length === 1) {
        const { marks, texts, name, at } = current
        const all = (node: number): number[] => (node < 0 ? [] : [...marks[node].own, ...all(marks[node].parent)])
        functions.push({ name, at, mark: marks[0].own[0] ?? null, instructions: texts.map(({ text, node, at }) => ({ text, marks: all(node), at })) })
        current = null
      } else if (top && NOT_CODE.has(closed.head) && open.at(-1)) {
        const parent = open[open.length - 1]
        if ((closed.head === 'result' || closed.head === 'type') && parent.code) parent.text += ` ${closed.text}`
      }
    } else if (!top) {
      throw new Error(`unreadable WAT: ${token}`)
    } else if (top.head === '') {
      top.head = token
      top.text = token
      if (token === 'func' && open.length === 2) current = { marks: [{ parent: -1, own: [] }], name: '', at, texts: [] }
      if (!current) continue
      if (token === 'func') top.node = 0
      else {
        const parent = open[open.length - 2]
        top.code = !NOT_CODE.has(token)
        top.node = top.code ? current.marks.push({ parent: parent.node, own: [] }) - 1 : parent.node
        // An if comes after its condition, a block or a loop before its code
        if (parent.head === 'block' || parent.head === 'loop') {
          if (top.code) place(parent)
        } else if (parent.head === 'if' && (token === 'then' || token === 'else')) place(parent)
      }
    } else {
      if (top.head === 'func' && current && !current.name) {
        current.name = token.replace(/^\$/, '')
        current.at = at - token.length
      }
      if (current && HOLDS_CODE.has(top.head) && (top.bare || BARE.test(token))) {
        // An instruction with no parentheses, or what the last one is given
        place(top)
        if (BARE.test(token)) top.bare = current.texts[current.texts.push({ text: token, node: top.node, at: at - token.length }) - 1]
        else if (top.bare) top.bare.text += ` ${token}`
      } else top.text += ` ${token}`
    }
  }
  return functions
}

// A position in a source, both counted from 0, the column in UTF-16 units,
// as a source map counts them
export interface Place {
  path: string
  line: number
  column: number
}

// The instructions that stand for something of their own: a call, a test and
// what can trap. Any other is its statement's.
const OWN = /^(?:call|if|unreachable|memory\.|table\.|(?:i32|i64)\.(?:div|rem)_|(?:i32|i64)\.trunc_f|\w+\.(?:load|store))/

// Spaces, comments and dots
const BLANK = /(?:[\s.]|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*/y

// The place of each instruction of a function, null for none. `sources` are
// the modules' texts.
export class Places {
  private readonly lines = new Map<string, LineMap>()
  private readonly placed = new Map<number, Place | null>()
  constructor(private readonly marks: readonly Mark[], private readonly sources: ReadonlyMap<string, string>) {}

  of(instructions: readonly WatInstruction[]): (Place | null)[] {
    const out: (Place | null)[] = []
    let before: { place: Place; statement: number } | null = null
    for (const { text, marks } of instructions) {
      const statement = marks.find((n) => this.marks[n].statement)
      const own = marks.length > 0 ? this.place(marks[0]) : null
      const around = statement === undefined ? null : this.place(statement)
      let place = own
      const test = /^(?:if|br_if)\b/.test(text) ? out.at(-1) : null
      if (test) {
        // A branch is where its test is
        place = test
      } else if (own && around && !OWN.test(text) && own.path === around.path && own.line === around.line) {
        // What a statement does on a line after a call in it goes on from the
        // call: a step does not come back for it.
        place = before && before.statement === statement && before.place.line === around.line ? before.place : around
      }
      before = place && statement !== undefined ? { place, statement } : null
      out.push(place)
    }
    return out
  }

  place(n: number): Place | null {
    let place = this.placed.get(n)
    if (place === undefined) {
      place = this.find(this.marks[n])
      this.placed.set(n, place)
    }
    return place
  }

  private find(mark: Mark): Place | null {
    const source = this.sources.get(mark.path)
    if (source === undefined) return null
    const map = this.lines.get(mark.path) ?? new LineMap(source)
    this.lines.set(mark.path, map)
    let offset = mark.offset
    if (mark.after) {
      BLANK.lastIndex = offset
      BLANK.exec(source)
      offset = BLANK.lastIndex
    }
    if (offset >= source.length) return null
    const { line, col } = map.offsetToPosition(offset)
    return { path: mark.path, line, column: col }
  }
}
