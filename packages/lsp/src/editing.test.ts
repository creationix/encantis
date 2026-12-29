// The language server's outline, rename, completion and signature help, and
// documents of a web editor's file system, driven through a connection that
// only keeps the handlers the server registers.

import { describe, expect, test } from 'bun:test'
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { type CodeAction, type CompletionItem, CompletionItemKind, type Connection, type DocumentSymbol, type SignatureHelp, type WorkspaceEdit } from 'vscode-languageserver/lib/common/api'
import { posix, win32 } from 'node:path'
import type { Module } from '@encantis/compiler/ast'
import { typecheck } from '@encantis/compiler/checker'
import { parse } from '@encantis/compiler/parser'
import { pathFor, pathOf, uriFor, uriOf } from './paths'
import { type ServerOptions, startServer } from './serve'

type Handler = (params: unknown) => unknown

function server(options: ServerOptions = {}) {
  const handlers = new Map<string, Handler>()
  const sent = new Map<string, { message: string }[]>()
  const registered: unknown[] = []
  const notified: unknown[] = []
  const connection = new Proxy({}, {
    get(_target, name: string) {
      if (name === 'client') return { register: async (type: { method: string }, options: unknown) => registered.push([type.method, options]) }
      if (name === 'languages') return { semanticTokens: { on: (h: Handler) => handlers.set('tokens', h) }, inlayHint: { on: (h: Handler) => handlers.set('onInlayHint', h) }, callHierarchy: { onPrepare: (h: Handler) => handlers.set('prepare', h), onIncomingCalls: (h: Handler) => handlers.set('incoming', h), onOutgoingCalls: (h: Handler) => handlers.set('outgoing', h) } }
      if (name === 'listen') return () => {}
      if (name === 'sendDiagnostics') return (p: { uri: string; diagnostics: { message: string }[] }) => sent.set(p.uri, p.diagnostics)
      if (name === 'sendNotification') return (_type: unknown, params: unknown) => notified.push(params)
      return (handler: Handler) => {
        handlers.set(name, handler)
        return { dispose() {} }
      }
    },
  }) as Connection
  startServer(connection, options)
  let version = 1
  const position = (text: string, offset: number) => {
    const before = text.slice(0, offset)
    return { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
  }
  return {
    sent,
    registered,
    notified,
    async open(uri: string, text: string) {
      sent.delete(uri)
      handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: version++, text } })
      for (let i = 0; i < 200 && !sent.has(uri); i++) await Bun.sleep(5)
    },
    async change(uri: string, text: string) {
      sent.delete(uri)
      handlers.get('onDidChangeTextDocument')?.({ textDocument: { uri, version: version++ }, contentChanges: [{ text }] })
      for (let i = 0; i < 200 && !sent.has(uri); i++) await Bun.sleep(5)
    },
    // A request at an offset of a document's text
    at<T>(name: string, uri: string, text: string, offset: number, more: object = {}): T {
      return handlers.get(name)?.({ textDocument: { uri }, position: position(text, offset), ...more }) as T
    },
    ask<T>(name: string, params: unknown): T {
      return handlers.get(name)?.(params) as T
    },
  }
}

// The text with a document's edits applied
function applied(text: string, edit: WorkspaceEdit, uri: string): string {
  const lines = text.split('\n')
  const offset = (p: { line: number; character: number }) => lines.slice(0, p.line).reduce((n, l) => n + l.length + 1, 0) + p.character
  const edits = [...(edit.changes?.[uri] ?? [])].sort((a, b) => offset(b.range.start) - offset(a.range.start))
  return edits.reduce((t, e) => t.slice(0, offset(e.range.start)) + e.newText + t.slice(offset(e.range.end)), text)
}

const uri = 'file:///project/shapes.ents'
const SHAPES = `import "env" (
  "log" func log(x: i32)
)
type Point = (x: i32, y: i32)
global origin: Point = Point(0, 0)
def scale = 3
func len2(p: Point) -> i32 => p.x * p.x + p.y * p.y
func shift(p: *mut Point, by: i32) {
  p.x += by
}
export func area(p: Point, k: i32) -> i32 {
  let w = p.x * k
  let h = p.y * k
  return w * h
}
test "area" {
  func square(n: i32) -> i32 => n * n
  assert area(Point(2, 3), 1) == square(1) * 6
}
`

describe('the outline', () => {
  const names = (symbols: DocumentSymbol[]): unknown[] => symbols.map((s) => (s.children ? [s.name, names(s.children)] : s.name))

  test('lists the declarations, with what is inside them', async () => {
    const s = server()
    await s.open(uri, SHAPES)
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(names(symbols)).toEqual([
      ['import "env"', ['log']],
      ['Point', ['x', 'y']],
      'origin',
      'scale',
      'len2',
      'shift',
      'area',
      ['test "area"', ['square']],
    ])
    // A name is selected where it is written, and an export says so.
    const area = symbols.find((x) => x.name === 'area') as DocumentSymbol
    expect(area.selectionRange.start).toEqual({ line: 10, character: 12 })
    // A type is shown by its name, as written (#310), and a struct's fields
    // with their types (#311)
    expect(area.detail).toBe('export (p: Point, k: i32) -> i32')
    expect(symbols.find((x) => x.name === 'shift')?.detail).toBe('(p: *mut Point, by: i32) -> ()')
    expect(symbols.find((x) => x.name === 'Point')?.children?.map((f) => f.detail)).toEqual(['i32', 'i32'])
  })

  test('marks an inline function', async () => {
    const s = server()
    await s.open(uri, 'inline func sq(x: i32) -> i32 => x * x\nexport inline func cube(x: i32) -> i32 => x * sq(x)\n')
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(symbols.map((x) => x.detail)).toEqual(['inline (x: i32) -> i32', 'export inline (x: i32) -> i32'])
    // A comment between the keywords that says func is none (#630 review)
    const commented = 'inline /* func */ func sq(x: i32) -> i32 => x\n'
    await s.open(uri, commented)
    const [sq] = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(sq.detail).toBe('inline (x: i32) -> i32')
    expect(sq.selectionRange.start).toEqual({ line: 0, character: commented.indexOf('sq(') })
  })

  test('lists the functions declared in a body inside the function', async () => {
    const s = server()
    const text = `export func f(n: u32) -> u32 {
  func g(x: u32) -> u32 {
    func h() -> u32 => n
    return x + h()
  }
  if n > 1 {
    func k() -> u32 => 2
    return k()
  }
  return g(n)
}
`
    await s.open(uri, text)
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(names(symbols)).toEqual([['f', [['g', ['h']], 'k']]])
  })

  // In a test as in a function: those at its top and those in its blocks,
  // and the test named as a string is written
  test('lists the functions declared in a test\'s blocks inside the test', async () => {
    const s = server()
    const text = `test "say \\"hi\\"" {
  let z: u32 = 1
  func plus(x: u32) -> u32 => x + z
  if true {
    func deep() -> u32 => z
    assert deep() == 1
  }
  for i in 2 {
    func step() -> u32 => i + z
    assert step() > 0
  }
  assert plus(1) == 2
}
`
    await s.open(uri, text)
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(names(symbols)).toEqual([['test "say \\"hi\\""', ['plus', 'deep', 'step']]])
  })

  // A test's name is selected to its closing quote, past an escaped one, and
  // one that does not parse yet is named as it is once it parses
  test('names and selects a test whose name holds escapes, parsed or not', async () => {
    const s = server()
    const text = `export func f() -> u32 => 1
test "q\\"uote" {
  assert f() == 1
}
test "c\\x01" {
  assert f( == 1
}
test "ok\\x01" {
  assert f() == 1
}
`
    await s.open(uri, text)
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(symbols.map((x) => x.name)).toEqual(['f', 'test "q\\"uote"', 'test "c\\x01"', 'test "ok\\x01"'])
    expect(symbols[1].selectionRange).toEqual({ start: { line: 1, character: 5 }, end: { line: 1, character: 14 } })
  })

  test('keeps a declaration that does not parse while it is written', async () => {
    const s = server()
    await s.open(uri, SHAPES)
    await s.change(uri, SHAPES.replace('  return w * h', '  return w * (h'))
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri } })
    expect(symbols.map((x) => x.name)).toEqual(['import "env"', 'Point', 'origin', 'scale', 'len2', 'shift', 'area', 'test "area"'])
  })
})

describe('rename', () => {
  async function renamed(text: string, at: number, newName: string): Promise<string> {
    const s = server()
    await s.open(uri, text)
    expect(s.at('onPrepareRename', uri, text, at)).not.toBeNull()
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', uri, text, at, { newName })
    return applied(text, edit, uri)
  }
  async function refused(text: string, at: number, newName: string): Promise<string> {
    const s = server()
    await s.open(uri, text)
    try {
      await s.at<Promise<WorkspaceEdit>>('onRenameRequest', uri, text, at, { newName })
    } catch (e) {
      return (e as Error).message
    }
    throw new Error('not refused')
  }

  const PAINT = `enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8) }
func light(c: Color) -> u8 => if let Red = c {
  128
} elif let Rgb(r, _, _) = c {
  r
} elif let Hsl(l:) = c {
  l
}
func pick(comptime T: type, x: T) -> u32 => if let Red = x { 1 } else { 0 }
func f() -> u32 => light(Hsl(l: 3, h: 1, s: 2)) + pick(Red)
`

  test('an enum, a variant and a payload field', async () => {
    const enumRenamed = await renamed(PAINT, PAINT.indexOf('Color'), 'Paint')
    expect(enumRenamed).toContain('enum Paint {')
    expect(enumRenamed).toContain('func light(c: Paint)')
    const variant = await renamed(PAINT, PAINT.indexOf('Red'), 'Crimson')
    expect(variant.match(/Crimson/g)?.length).toBe(4)
    expect(variant).not.toContain('Red')
    // A shorthand is written out where only the field is renamed
    const field = await renamed(PAINT, PAINT.indexOf('l: u8'), 'light')
    expect(field).toContain('Hsl(h: u8, s: u8, light: u8)')
    expect(field).toContain('Hsl(light: l) = c')
    expect(field).toContain('Hsl(light: 3, h: 1, s: 2)')
    expect(await refused(PAINT, PAINT.indexOf('Red'), 'red')).toContain("'red' is not a type's name")
  })

  test('a local, at its declaration and at its uses', async () => {
    const out = await renamed(SHAPES, SHAPES.indexOf('w * h'), 'width')
    expect(out).toContain('let width = p.x * k')
    expect(out).toContain('return width * h')
  })

  test("a function where its name is written, not at `func`, and a type", async () => {
    const out = await renamed(SHAPES, SHAPES.indexOf('len2'), 'norm2')
    expect(out).toContain('func norm2(p: Point)')
    const typed = await renamed(SHAPES, SHAPES.indexOf('Point ='), 'Pt')
    expect(typed).toContain('type Pt = (x: i32, y: i32)')
    expect(typed).toContain('global origin: Pt = Pt(0, 0)')
  })

  test('an exported function keeps the name the host knows it by', async () => {
    const out = await renamed(SHAPES, SHAPES.indexOf('area('), 'surface')
    expect(out).toContain('export "area" func surface(p: Point, k: i32)')
    expect(out).toContain('assert surface(Point(2, 3), 1)')
  })

  test('is refused where the new name would mean something else or is no name', async () => {
    // The global, used in area, would be hidden there by its parameter k.
    const used = SHAPES.replace('let w = p.x * k', 'let w = p.x * k * gain').replace('def scale = 3', 'def scale = 3\nglobal gain: i32 = 2')
    expect(await refused(used, used.indexOf('gain:'), 'k')).toContain('some of its uses would mean another thing')
    // A def cannot take the name of a parameter at all.
    const def = SHAPES.replace('let w = p.x * k', 'let w = p.x * k * scale')
    expect(await refused(def, def.indexOf('scale ='), 'k')).toContain("'k' is already declared: a parameter cannot reuse the name of a def")
    // Two locals of a name in one scope
    expect(await refused(SHAPES, SHAPES.indexOf('w * h'), 'h')).toContain("'h' is already declared")
    for (const word of ['loop', 'to', 'within', 'asbits']) {
      expect(await refused(SHAPES, SHAPES.indexOf('w * h'), word)).toBe(`'${word}' is a keyword: choose another name`)
    }
    expect(await refused(SHAPES, SHAPES.indexOf('w * h'), 'min')).toBe("'min' is a builtin")
    expect(await refused(SHAPES, SHAPES.indexOf('w * h'), 'u32')).toBe("'u32' is a type")
    expect(await refused(SHAPES, SHAPES.indexOf('Point ='), 'point')).toContain("is not a type's name")
  })

  test('unreachable is a name where declared and a trap otherwise', async () => {
    const text = 'func f(unreachable: u32) -> u32 => unreachable'
    const other = text.replaceAll('unreachable', 'n')
    for (const at of [text.indexOf('unreachable'), text.lastIndexOf('unreachable')]) {
      expect(await renamed(text, at, 'n')).toBe(other)
    }
    expect(await renamed(other, other.lastIndexOf('n'), 'unreachable')).toBe(text)
    const trap = 'func f() { unreachable }'
    const s = server()
    await s.open(uri, trap)
    expect(s.at('onPrepareRename', uri, trap, trap.indexOf('unreachable'))).toBeNull()
  })

  test('a named result is renamed at its declaration and its reads and writes', async () => {
    const text = 'func f() -> (total: u32) {\n  total = 1\n  total += 2\n}\n'
    for (const at of [text.indexOf('total'), text.lastIndexOf('total')]) {
      expect(await renamed(text, at, 'sum')).toBe(text.replaceAll('total', 'sum'))
    }
  })

  test('a named result used as both field and value keeps its shorthand', async () => {
    const text = 'func f() -> (count: u32, ok: bool) { count = 1\n return (count:, ok: true) }\nfunc g() -> u32 => f().count'
    expect(await renamed(text, text.lastIndexOf('count'), 'total')).toBe(text.replaceAll('count', 'total'))
  })

  test('a local bound by a field of its name keeps the field, and the field renamed keeps the local', async () => {
    const text = `export func pair(n: u32) -> (count: u32, clipped: bool) {
  count = n + 1
  return (count: count, clipped: n > 5)
}
export func f(n: u32) -> u32 {
  let (count:, clipped:) = pair(n)
  return if clipped { 0 } else { count }
}
export func g(n: u32) -> u32 => pair(n).count
`
    const out = await renamed(text, text.indexOf('return if clipped') + 10, 'cut')
    expect(out).toContain('let (count:, clipped: cut) = pair(n)')
    expect(out).toContain('return if cut { 0 } else { count }')
    // Renaming the result leaves the caller's local alone.
    for (const at of [text.indexOf('count: u32'), text.indexOf('count: count'), text.indexOf('.count') + 1]) {
      expect(await renamed(text, at, 'total')).toBe(`export func pair(n: u32) -> (total: u32, clipped: bool) {
  total = n + 1
  return (total: total, clipped: n > 5)
}
export func f(n: u32) -> u32 {
  let (total: count, clipped:) = pair(n)
  return if clipped { 0 } else { count }
}
export func g(n: u32) -> u32 => pair(n).total
`)
    }
  })

  test("a struct's field, where its type declares it and wherever it is named", async () => {
    // From a use: the type, the reads and the write, and not the x of log
    const out = await renamed(SHAPES, SHAPES.indexOf('p.x') + 2, 'left')
    expect(out).toContain('type Point = (left: i32, y: i32)')
    expect(out).toContain('p.left * p.left + p.y * p.y')
    expect(out).toContain('  p.left += by')
    expect(out).toContain('let w = p.left * k')
    expect(out).toContain('"log" func log(x: i32)')
    // In a constructor and in a pattern: a shorthand is written out, and the
    // variable it stands for keeps its name
    const text = `type Point = (x: i32, y: i32)
export func f(x: i32) -> i32 {
  let p = Point(x:, y: 2)
  let (x: a, y:) = p
  return a + y + p.x
}
`
    expect(await renamed(text, text.indexOf('x: i32'), 'left')).toBe(text.replace('Point(x:', 'Point(left: x').replace('(x: a', '(left: a').replace('p.x', 'p.left').replace('(x: i32', '(left: i32'))
    expect(await renamed(text, text.indexOf('y: i32'), 'top')).toBe(text.replace('y: 2', 'top: 2').replace('y:)', 'top: y)').replace('y: i32', 'top: i32'))
    // A builtin is no name to rename
    const s = server()
    await s.open(uri, SHAPES)
    expect(s.at('onPrepareRename', uri, SHAPES, SHAPES.indexOf('i32'))).toBeNull()
  })

  test('a keyword is no name to rename, also where a declaration starts with it', async () => {
    // A data a test declares, where another test declares one of its name
    // too, is defined where its declaration starts, at `data`: the keyword is
    // not its name.
    const text = 'export func f() -> u32 => 1\ntest "t" {\n  data b: *[2]u32 = [1, 2]\n  assert b[0] == 1\n}\ntest "u" {\n  data b: *[2]u32 = [3, 4]\n  assert b[1] == 4\n}\n'
    const s = server()
    await s.open(uri, text)
    expect(s.at('onPrepareRename', uri, text, text.indexOf('data b'))).toBeNull()
    expect(s.at<{ placeholder: string } | null>('onPrepareRename', uri, text, text.indexOf('b: *'))?.placeholder).toBe('b')
  })

  test('a field is not renamed where its struct is given for another that keeps the name', async () => {
    const text = `type Point = (x: i32, y: i32)
type Spot = (x: i32, y: i32)
export func f(p: Point) -> i32 {
  let s: Spot = p
  return s.x
}
`
    expect(await refused(text, text.indexOf('x: i32'), 'left')).toContain("renamed to 'left', the program would not check")
  })

  test('a field is renamed in each module of the workspace that names it, the results its import writes too', async () => {
    const lib = 'file:///ws/lib.ents'
    const main = 'file:///ws/main.ents'
    const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    // A comment may stand between import and the module's path
    const mainText = 'import /* shared */ "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nexport func f() -> u32 => pair(3).count\n'
    const files = new Map([[pathOf(lib) as string, libText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [lib, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(lib, libText)
    const rename = (offset: number, newName: string) => s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, offset, { newName })
    // main.ents reads count
    const edit = await rename(libText.indexOf('count:'), 'total')
    expect(applied(libText, edit, lib)).toBe('export func pair(n: u32) -> (total: u32, clipped: bool) => (total: n, clipped: n > 9)\n')
    expect(applied(mainText, edit, main)).toBe(mainText.replace('(count: u32', '(total: u32').replace('.count', '.total'))
    // and from there, the same
    await s.open(main, mainText)
    const there = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', main, mainText, mainText.indexOf('.count') + 1, { newName: 'total' })
    expect([applied(libText, there, lib), applied(mainText, there, main)]).toEqual([applied(libText, edit, lib), applied(mainText, edit, main)])
    // It names clipped only in its import
    const cut = await rename(libText.indexOf('clipped:'), 'cut')
    expect(applied(libText, cut, lib)).toBe('export func pair(n: u32) -> (count: u32, cut: bool) => (count: n, cut: n > 9)\n')
    expect(applied(mainText, cut, main)).toContain('(count: u32, cut: bool)')
  })

  // A module that never writes pair(n).count still needs count, where it
  // gives what pair returns to a struct of its own with those fields.
  test('a field another module needs to give a whole value to another struct is not renamed', async () => {
    const lib = 'file:///ws/lib.ents'
    const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\nexport func other() -> (left: u32, right: u32) => (left: 1, right: 2)\n'
    const mainText = `import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)
type Pair = (count: u32, clipped: bool)
func take(p: Pair) -> u32 => 1
export func f() -> u32 => take(pair(3))
`
    const files = new Map([[pathOf(lib) as string, libText], [pathOf('file:///ws/main.ents') as string, mainText]])
    const s = server({ findFiles: async () => [lib, 'file:///ws/main.ents'], readFile: async (path) => files.get(path) ?? null })
    await s.open(lib, libText)
    const rename = (offset: number, newName: string) => s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, offset, { newName })
    for (const field of ['count:', 'clipped:']) {
      await expect(rename(libText.indexOf(field), 'renamed')).rejects.toThrow('main.ents, which uses this module, would not check')
    }
    // A struct no other module gives elsewhere
    expect(applied(libText, await rename(libText.indexOf('left:'), 'first'), lib)).toContain('-> (first: u32, right: u32) => (first: 1, right: 2)')
  })

  // A struct is not imported: a module that uses another's declares it again,
  // and what its import writes ties the two (#739)
  test('a struct each module declares, tied by an import, is renamed in both, and in a third that names it', async () => {
    const texts: Record<string, string> = {
      'lib.ents': 'type P = (xx: u32, yy: u32)\nexport func mk() -> P => P(1, 2)\nexport func half(comptime n: u32) -> (low: u32, high: u32) => (low: n / 2, high: n - n / 2)\n',
      'mid.ents': 'import "./lib" (\n  "mk" func mk() -> Q\n  "half" func half(comptime n: u32) -> (low: u32, high: u32)\n)\ntype Q = (xx: u32, yy: u32)\nexport func two() -> u32 { let q: Q = mk()  return q.xx + mk().xx + half(9).low }\n',
      'top.ents': 'import "./mid" "two" func two() -> u32\ntype R = (xx: u32)\nexport func top() -> u32 => two() + R(1).xx\n',
    }
    const s = serverOf(texts)
    const lib = `${ws}lib.ents`
    const mid = `${ws}mid.ents`
    await s.open(mid, texts['mid.ents'])
    const shown = async (find: string, includeDeclaration: boolean) => (await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', mid, texts['mid.ents'], texts['mid.ents'].indexOf(find), { context: { includeDeclaration } })).map((p) => `${p.uri.slice(ws.length)} ${p.range.start.line}:${p.range.start.character}`)
    // The type of each module, and the reads of either
    expect(await shown('xx + mk', false)).toEqual(['mid.ents 5:53', 'mid.ents 5:63'])
    // (the file that declares the field named first: mid.ents's own, then lib.ents's)
    expect(await shown('xx + mk', true)).toEqual(['mid.ents 4:10', 'mid.ents 5:53', 'mid.ents 5:63', 'lib.ents 0:10'])
    expect(await shown('low }', true)).toEqual(['lib.ents 2:38', 'lib.ents 2:63', 'mid.ents 2:40', 'mid.ents 5:76'])
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', mid, texts['mid.ents'], texts['mid.ents'].indexOf('xx: u32'), { newName: 'wide' })
    expect(applied(texts['lib.ents'], edit, lib)).toStartWith('type P = (wide: u32, yy: u32)\n')
    expect(applied(texts['mid.ents'], edit, mid)).toContain('type Q = (wide: u32, yy: u32)\nexport func two() -> u32 { let q: Q = mk()  return q.wide + mk().wide + half(9).low }')
    // top.ents's R is a struct of its own
    expect(edit.changes?.[`${ws}top.ents`]).toBeUndefined()
    // A result of a generic, which its import writes too
    const low = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', mid, texts['mid.ents'], texts['mid.ents'].indexOf('low }'), { newName: 'small' })
    expect(applied(texts['lib.ents'], low, lib)).toContain('-> (small: u32, high: u32) => (small: n / 2,')
    expect(applied(texts['mid.ents'], low, mid)).toContain('-> (small: u32, high: u32)\n)')
    expect(applied(texts['mid.ents'], low, mid)).toContain('half(9).small }')
  })

  test('a file that changes while the rename is checked is not edited, and an edit says its version', async () => {
    const text = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    let listed = (_: string[]) => {}
    let asked = false
    const s = server({
      findFiles: () => {
        asked = true
        return new Promise<string[]>((resolve) => {
          listed = resolve
        })
      },
    })
    s.ask('onInitialize', { capabilities: { workspace: { workspaceEdit: { documentChanges: true } } } })
    await s.open(uri, text)
    // The workspace is listed while the field is renamed; the file is edited then
    const pending = s.at<Promise<WorkspaceEdit>>('onRenameRequest', uri, text, text.indexOf('count:'), { newName: 'total' })
    for (let i = 0; i < 200 && !asked; i++) await Bun.sleep(5)
    expect(asked).toBe(true)
    await s.change(uri, `// a line above\n${text}`)
    listed([])
    await expect(pending).rejects.toThrow('The file changed while the rename was checked')
    // Unchanged, the edit is of the version it was made of
    asked = false
    const again = s.at<Promise<WorkspaceEdit>>('onRenameRequest', uri, `// a line above\n${text}`, text.indexOf('count:') + 16, { newName: 'total' })
    for (let i = 0; i < 200 && !asked; i++) await Bun.sleep(5)
    listed([])
    const edit = await again
    expect(edit.changes).toBeUndefined()
    const [change] = edit.documentChanges as { textDocument: { uri: string; version: number }; edits: unknown[] }[]
    expect(change.textDocument).toEqual({ uri, version: 2 })
    expect(change.edits.length).toBe(2)
  })

  test('a field is not renamed while the workspace cannot be listed, and the listing is not an old one', async () => {
    const lib = 'file:///ws/lib.ents'
    const main = 'file:///ws/main.ents'
    const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    const files = new Map([[pathOf(lib) as string, libText]])
    let found: () => Promise<string[]> = async () => {
      throw new Error('no workspace')
    }
    const s = server({ findFiles: () => found(), readFile: async (path) => files.get(path) ?? null })
    await s.open(lib, libText)
    const rename = () => s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, libText.indexOf('count:'), { newName: 'total' })
    await expect(rename()).rejects.toThrow("the workspace's files could not all be listed, so the modules that use this one could not be checked: no workspace")
    // A search keeps its listing a while; a rename lists the files again, and
    // finds the module that came since
    found = async () => [lib]
    await s.ask<Promise<unknown>>('onWorkspaceSymbol', { query: '' })
    files.set(pathOf(main) as string, 'import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nexport func f() -> u32 => pair(3).count\n')
    found = async () => [lib, main]
    expect(applied(files.get(pathOf(main) as string) as string, await rename(), main)).toContain('pair(3).total')
  })

  test('a field is not renamed where a module that may use it cannot be checked', async () => {
    const lib = 'file:///ws/lib.ents'
    const main = 'file:///ws/main.ents'
    const other = 'file:///ws/other.ents'
    const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    const uses = 'import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nexport func f() -> u32 => pair(3).count\n'
    const files = new Map<string, string | null>([[pathOf(lib) as string, libText], [pathOf(other) as string, 'func unfinished(\n']])
    const s = server({ findFiles: async () => [lib, main, other], readFile: async (path) => files.get(path) ?? null })
    await s.open(lib, libText)
    const rename = () => s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, libText.indexOf('count:'), { newName: 'total' })
    // A file that is listed and cannot be read may be one that uses it
    await expect(rename()).rejects.toThrow(`${pathOf(main)} could not be read, so whether it uses this module could not be checked`)
    // One that uses it and does not parse, for a declaration that has
    // nothing to do with it: what parses of it imports lib. (other.ents does
    // not parse either, and imports nothing.)
    files.set(pathOf(main) as string, `${uses}func unfinished(\n`)
    await expect(rename()).rejects.toThrow('main.ents, which uses this module, does not parse yet, so it could not be checked')
    // One whose import of it is in what does not parse yet: a test whose
    // brace is not closed, which the recovery of the rest leaves out
    const reads = 'test "reads count" {\n  import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\n  assert pair(3).count == 3\n'
    files.set(pathOf(main) as string, `export func g() -> u32 => 1\n${reads}`)
    await expect(rename()).rejects.toThrow('main.ents, which uses this module, does not parse yet, so it could not be checked')
    // ... or through another module that holds it
    files.set(pathOf('file:///ws/mid.ents') as string, 'import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nexport func two() -> u32 => 2\n')
    files.set(pathOf(main) as string, `export func g() -> u32 => 1\n${reads.replace('import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)', 'import "./mid" "two" func two() -> u32')}`)
    await expect(rename()).rejects.toThrow('main.ents, which uses this module, does not parse yet, so it could not be checked')
    files.delete(pathOf('file:///ws/mid.ents') as string)
    // ... or in an import still being written
    files.set(pathOf(main) as string, 'export func g() -> u32 => 1\nimport "./lib" (\n  "pair" func pair(n: u32) ->\n')
    await expect(rename()).rejects.toThrow('main.ents, which uses this module, does not parse yet, so it could not be checked')
    // One that imports it, and whose program does not load
    files.set(pathOf(main) as string, `import "./gone" "g" func g() -> u32\n${uses}`)
    await expect(rename()).rejects.toThrow('main.ents, which imports this module, could not be checked: its program does not load')
    // Once it parses and loads, it is checked
    files.set(pathOf(main) as string, uses)
    expect(applied(uses, await rename(), main)).toBe(uses.replace('(count:', '(total:').replace('.count', '.total'))
    // An import that is commented out is none
    files.set(pathOf(main) as string, 'export func g() -> u32 => 1\ntest "t" {\n  // import "./lib" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\n  assert true\n')
    expect(applied(libText, await rename(), lib)).toContain('-> (total: u32, clipped: bool) => (total: n,')
    files.set(pathOf(main) as string, 'export func f() -> u32 => 1\n')
    expect(applied(libText, await rename(), lib)).toContain('-> (total: u32, clipped: bool) => (total: n,')
  })

  test('a field is not renamed where the workspace is listed in part, and a search shows the part', async () => {
    const lib = 'file:///ws/lib.ents'
    const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n'
    const s = server({
      findFiles: async () => ({ uris: [lib, 'file:///ws/other.ents'], incomplete: '/ws/locked could not be read (EACCES)' }),
      readFile: async (path) => (path === pathOf('file:///ws/other.ents') ? 'export func other() -> u32 => 1\n' : null),
    })
    await s.open(lib, libText)
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, libText.indexOf('count:'), { newName: 'total' })).rejects.toThrow(
      "the workspace's files could not all be listed, so the modules that use this one could not be checked: /ws/locked could not be read (EACCES)",
    )
    // A name that is no field needs no other module checked
    expect(applied(libText, await s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, libText.indexOf('n: u32'), { newName: 'k' }), lib)).toContain('pair(k: u32)')
    const found = await s.ask<Promise<{ name: string }[]>>('onWorkspaceSymbol', { query: '' })
    expect(found.map((f) => f.name)).toContain('other')
  })
})

describe('an enum: definition, references and highlights', () => {
  const COLORS = `enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
global gl: Color = Rgb(1, 2, 3)
func mk(k: u8) -> Color => Rgb(r: k, g: 0, b: k)
func f(c: Color) -> u8 => if let Red = c { 0 } elif let Rgb(r: x, g:, b:) = c { x + g + b }
func g() -> u8 => f(mk(1)) + f(gl) + f(Red)
`
  type Place = { uri?: string; range: { start: { line: number; character: number } }; kind?: number }
  const at = (p: Place) => `${p.range.start.line}:${p.range.start.character}${p.kind === undefined ? '' : p.kind === 3 ? ':write' : ':read'}`
  // The nth place the text writes `word` at, from 0
  const nth = (word: string, n: number) => {
    let offset = -1
    for (let i = 0; i <= n; i++) offset = COLORS.indexOf(word, offset + 1)
    return offset
  }

  test('at the declaration of the enum, of a variant and of a payload field, and at each use', async () => {
    const s = server()
    await s.open(uri, COLORS)
    const color = ['0:5', '1:11', '2:18', '3:10']
    const rgb = ['0:18', '1:19', '2:27', '3:56']
    const r = ['0:22', '2:31', '3:60']
    for (const [word, places] of [['Color', color], ['Rgb', rgb], ['r:', r]] as const) {
      for (let n = 0; n < places.length; n++) {
        const offset = nth(word, n)
        expect(at(s.at<Place>('onDefinition', uri, COLORS, offset))).toBe(places[0])
        expect((await s.at<Place[] | Promise<Place[]>>('onReferences', uri, COLORS, offset, { context: { includeDeclaration: true } })).map(at)).toEqual(places)
        // The declaration is a write. (A use followed by `=` is one too, as
        // the highlight of any name has it: `gl: Color = ...`.)
        const highlights = s.at<Place[]>('onDocumentHighlight', uri, COLORS, offset)
        expect(highlights.map((h) => at({ range: h.range }))).toEqual(places)
        expect(highlights[0].kind).toBe(3)
      }
    }
    // A unit variant, where it is declared and where it is a value or a pattern
    for (let n = 0; n < 3; n++) {
      expect((await s.at<Promise<Place[]>>('onReferences', uri, COLORS, nth('Red', n), { context: { includeDeclaration: false } })).map(at)).toEqual(['3:33', '4:39'])
    }
  })

  test('a payload field is shown with its type where it is declared and named', async () => {
    const s = server()
    await s.open(uri, COLORS)
    for (const offset of [nth('r:', 0), nth('r:', 1), nth('r:', 2)]) {
      expect(s.at<{ contents: { value: string } }>('onHover', uri, COLORS, offset).contents.value).toBe('```encantis\nr: u8\n```')
    }
    // A shorthand is the binding it declares
    expect(s.at<{ contents: { value: string } }>('onHover', uri, COLORS, nth('g:', 2)).contents.value).toContain('let g')
  })

  test('an enum completes as an enum, its variants as its members', async () => {
    const s = server()
    const text = COLORS.replace('f(Red)', 'f(R)')
    await s.open(uri, text)
    const items = s.at<CompletionItem[]>('onCompletion', uri, text, text.indexOf('f(R)') + 3)
    const kind = (label: string) => items.find((i) => i.label === label)?.kind
    expect([kind('Color'), kind('Red'), kind('Rgb')]).toEqual([CompletionItemKind.Enum, CompletionItemKind.EnumMember, CompletionItemKind.EnumMember])
  })
})

describe('an enum: what the editor says where names meet', () => {
  type Place = { uri?: string; range: { start: { line: number; character: number } }; kind?: number }
  const at = (p: Place) => `${p.range.start.line}:${p.range.start.character}${p.kind === undefined ? '' : p.kind === 3 ? ':write' : ':read'}`
  const hovered = (s: ReturnType<typeof server>, file: string, text: string, offset: number) =>
    s.at<{ contents: { value: string } } | null>('onHover', file, text, offset)?.contents.value ?? null

  test("a pattern on another module's enum is that enum's variant, not the module's of its name", async () => {
    // (with the drive that a file has on Windows, as they are compared with the server's)
    const [json, main] = ['json', 'main'].map((name) => uriOf(pathOf(`file:///ws/${name}.ents`) as string))
    const jsonText = 'enum Json { None, Number(f64) }\nexport func num(x: f64) -> Json => Number(x)\n'
    const mainText = 'import "./json.ents" "num" func num(x: f64) -> Json\nenum Token { None, Word([]u8) }\nexport func val(x: f64) -> f64 => if let None = num(x) {\n  0.0\n} elif let Number(n) = num(x) {\n  n\n} else { 1.0 }\nexport func k() -> Token => None\n'
    const files = new Map([[pathOf(json) as string, jsonText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [json, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(main, mainText)
    const pattern = mainText.indexOf('None = num')
    expect(hovered(s, main, mainText, pattern)).toBe('```encantis\nvariant None: Json = 0\n```')
    // (it is found where the other module declares it, though this one has no name for it)
    const declared = s.at<Place>('onDefinition', main, mainText, pattern)
    expect([declared.uri, at(declared)]).toEqual([json, '0:12'])
    const found = await s.at<Promise<Place[]>>('onReferences', main, mainText, pattern, { context: { includeDeclaration: true } })
    expect(found.map((p) => [p.uri, at(p)])).toEqual([[json, '0:12'], [main, '2:41']])
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', main, mainText, pattern, { newName: 'Nothing' })).rejects.toThrow(
      "'None' here is a variant of Json that this module does not declare: rename it where it is declared",
    )
    // Token's None is used once, by k
    expect((await s.at<Promise<Place[]>>('onReferences', main, mainText, mainText.indexOf('None,'), { context: { includeDeclaration: false } })).map(at)).toEqual(['7:28'])
  })

  test('a module that restates an enum takes apart a value of it with its own variants', async () => {
    const json = 'file:///ws/json.ents'
    const main = 'file:///ws/main.ents'
    const jsonText = 'enum Json { None, Number(f64) }\nexport func num(x: f64) -> Json => Number(x)\n'
    const mainText = 'import "./json.ents" "num" func num(x: f64) -> Json\nenum Json { None, Number(f64) }\nexport func val(x: f64) -> f64 => if let None = num(x) {\n  0.0\n} elif let Number(n) = num(x) {\n  n\n} else { 1.0 }\n'
    const files = new Map([[pathOf(json) as string, jsonText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [json, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(main, mainText)
    expect((await s.at<Promise<Place[]>>('onReferences', main, mainText, mainText.indexOf('None,'), { context: { includeDeclaration: true } })).map(at)).toEqual(['1:12', '2:41'])
    expect(at(s.at<Place>('onDefinition', main, mainText, mainText.indexOf('Number(n)')))).toBe('1:18')
  })

  test('a bare variant is its own enum\'s, where another is expected', async () => {
    const text = 'enum Light { Red, Green }\nenum Color { Blue }\nfunc c() -> Color => Green\n'
    const s = server()
    await s.open(uri, text)
    expect(hovered(s, uri, text, text.indexOf('Green\n'))).toBe('```encantis\nvariant Green: Light = 1\n```')
  })

  test("a constructor's shorthand argument is the variable it reads; with a value, the field", async () => {
    const text = 'enum Color { Red, Rgb(r: u8, g: u8, b: u8) }\nexport func m(r: u8, g: u8) -> Color => Rgb(r:, g:, b: 0)\n'
    const s = server()
    await s.open(uri, text)
    const shorthand = text.indexOf('r:,')
    expect(hovered(s, uri, text, shorthand)).toBe('```encantis\ninput r: u8\n```')
    expect(at(s.at<Place>('onDefinition', uri, text, shorthand))).toBe('1:14')
    expect(at(s.at<Place>('onDefinition', uri, text, text.indexOf('b: 0')))).toBe('0:36')
  })

  test("a type's name given for a comptime type parameter or as a receiver is the type", async () => {
    const text = 'type Point = (x: i32, y: i32)\nfunc size_of(comptime T: type) -> u32 => sizeof(T)\nexport func f() -> u32 => size_of(Point) + Point.size_of()\n'
    const s = server()
    await s.open(uri, text)
    for (const offset of [text.indexOf('Point)'), text.indexOf('Point.')]) {
      expect(hovered(s, uri, text, offset)).toBe('```encantis\ntype Point = (x: i32, y: i32)\n```')
      expect(at(s.at<Place>('onDefinition', uri, text, offset))).toBe('0:5')
    }
  })

  test('a name of a refused pattern, and a variable given a refused value, are shown with no type', async () => {
    const text = 'enum Color { Red, Grey(b: u8) }\nfunc b(c: Color) -> u8 => 0\nfunc a(c: Color, t: bool) -> u8 {\n  let x = -t\n  if let Grey(b, extra) = c {\n    return b\n  }\n  return 0\n}\n'
    const s = server()
    await s.open(uri, text)
    const bound = text.indexOf('b, extra')
    const used = text.indexOf('return b') + 7
    for (const offset of [bound, used]) {
      expect(hovered(s, uri, text, offset)).toBe('```encantis\nlet b\n```')
      expect(at(s.at<Place>('onDefinition', uri, text, offset))).toBe('4:14')
      expect(s.at<Place[]>('onDocumentHighlight', uri, text, offset).map(at)).toEqual(['4:14:write', '5:11:read'])
    }
    expect(hovered(s, uri, text, text.indexOf('x ='))).toBe('```encantis\nlet x\n```')
    const hints = s.ask<{ label: string }[]>('onInlayHint', { textDocument: { uri }, range: { start: { line: 0, character: 0 }, end: { line: 9, character: 0 } } })
    expect(hints.map((h) => h.label)).toEqual([])
  })

  test('a def, a global and a parameter of a refused value are shown with no type, in completion too', async () => {
    const text = 'global gg = -true\ndef dd = -true\nfunc f(t: bool, q: Unknown) -> u32 {\n  let b = dd + gg\n  \n  return 0\n}\n'
    const s = server()
    await s.open(uri, text)
    expect(hovered(s, uri, text, text.indexOf('gg'))).toBe('```encantis\nglobal gg\n```')
    expect(hovered(s, uri, text, text.indexOf('dd +'))).toBe('```encantis\ndef dd\n```')
    expect(hovered(s, uri, text, text.indexOf('f('))).toBe('```encantis\nfunc f(t: bool, q: Unknown) -> u32\n```')
    const items = s.at<CompletionItem[]>('onCompletion', uri, text, text.indexOf('  \n') + 2)
    expect(['q', 'b', 'f'].map((label) => items.find((i) => i.label === label)?.detail)).toEqual([undefined, undefined, '(t: bool, q: Unknown) -> u32'])
  })

  test('an enum declared second declares nothing: no answer at its variants or fields, and the first stands', async () => {
    const text = 'enum Q { A(m: u8) }\nenum Q { B, C(n: u16) }\nenum R { B }\nfunc f(q: Q) -> R => B\n'
    const s = server()
    await s.open(uri, text)
    for (const offset of [text.indexOf('n: u16'), text.indexOf('B, C'), text.indexOf('C(n')]) {
      expect(hovered(s, uri, text, offset)).toBeNull()
      expect(s.at('onDefinition', uri, text, offset)).toBeNull()
      expect(s.at('onReferences', uri, text, offset, { context: { includeDeclaration: true } })).toBeNull()
      expect(s.at('onPrepareRename', uri, text, offset)).toBeNull()
    }
    // The first Q stands: its declaration and its use, never the second
    const use = text.indexOf('Q) ->')
    expect(at(s.at<Place>('onDefinition', uri, text, use))).toBe('0:5')
    expect((await s.at<Promise<Place[]>>('onReferences', uri, text, use, { context: { includeDeclaration: true } })).map(at)).toEqual(['0:5', '3:10'])
  })

  test("a variant whose name an earlier declaration has is its own enum's: hover, definition, references and rename", async () => {
    const text = 'enum A { Red, Green }\nenum B { Blue, Red }\nexport func f(b: B) -> u32 => if let Blue = b {\n  0\n} elif let Red = b {\n  1\n}\nexport func h() -> A => Red\n'
    const s = server()
    await s.open(uri, text)
    const declared = text.indexOf('Red }')
    const pattern = text.indexOf('Red = b')
    for (const offset of [declared, pattern]) {
      expect(hovered(s, uri, text, offset)).toBe('```encantis\nvariant Red: B = 1\n```')
      expect(at(s.at<Place>('onDefinition', uri, text, offset))).toBe('1:15')
      expect(s.at<Place[]>('onReferences', uri, text, offset, { context: { includeDeclaration: true } }).map(at)).toEqual(['1:15', '4:11'])
    }
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', uri, text, pattern, { newName: 'Rouge' })
    expect(applied(text, edit, uri)).toBe(text.replace('Blue, Red', 'Blue, Rouge').replace('Red = b', 'Rouge = b'))
  })

  test("a variant renamed where its enum is declared is checked against the modules that take its values apart", async () => {
    const json = 'file:///ws/json.ents'
    const main = 'file:///ws/main.ents'
    const jsonText = 'enum Json { None, Number(f64), Text(s: []u8) }\nexport func num(x: f64) -> Json => Number(x)\n'
    const mainText = 'import "./json.ents" "num" func num(x: f64) -> Json\nexport func val(x: f64) -> u32 => if let Text(s: t) = num(x) { t.len } else { 0 }\n'
    const files = new Map([[pathOf(json) as string, jsonText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [json, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(json, jsonText)
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', json, jsonText, jsonText.indexOf('Text'), { newName: 'Txt' })).rejects.toThrow(
      "renamed to 'Txt', main.ents, which uses this module, would not check: Json has no variant 'Text'",
    )
    await s.open(main, mainText)
    // A payload's field is renamed where its enum declares it too
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', main, mainText, mainText.indexOf('s: t'), { newName: 'q' })
    expect([applied(jsonText, edit, json), applied(mainText, edit, main)]).toEqual([jsonText.replace('Text(s:', 'Text(q:'), mainText.replace('Text(s: t)', 'Text(q: t)')])
  })

  test("in a generic's body: a shorthand argument, a comptime value parameter given as one, a pattern on another module's enum", async () => {
    const json = 'file:///ws/json.ents'
    const main = 'file:///ws/main.ents'
    const jsonText = 'enum Json { None, Number(f64) }\nexport func num(x: f64) -> Json => Number(x)\n'
    const mainText = 'import "./json.ents" "num" func num(x: f64) -> Json\ntype P = (n: u32, x: u32)\nfunc mk(comptime n: u32, x: u32) -> P => P(n:, x:)\nfunc pick(comptime T: type, x: f64, d: T) -> T => if let Number(v) = num(x) { d } else { d }\nexport func c(x: u32) -> u32 => mk(3, x).x + pick(1.0, 2:u32)\n'
    const files = new Map([[pathOf(json) as string, jsonText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [json, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(main, mainText)
    const shorthand = mainText.indexOf('x:)')
    expect(at(s.at<Place>('onDefinition', main, mainText, shorthand))).toBe('2:25')
    const n = mainText.indexOf('n:,')
    expect(s.at<Place[]>('onReferences', main, mainText, n, { context: { includeDeclaration: true } }).map(at)).toEqual(['2:17', '2:43'])
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', main, mainText, mainText.indexOf('comptime n') + 9, { newName: 'k' })
    expect(applied(mainText, edit, main)).toContain('func mk(comptime k: u32, x: u32) -> P => P(n: k, x:)')
    expect(hovered(s, main, mainText, mainText.indexOf('Number(v)'))).toBe('```encantis\nvariant Number: (f64) -> Json = 1\n```')
  })
})

describe('highlights', () => {
  type Highlight = { range: { start: { line: number; character: number } }; kind: number }
  const at = (h: Highlight) => `${h.range.start.line}:${h.range.start.character}:${h.kind === 3 ? 'write' : 'read'}`

  test("a name's declaration and assignments are writes, its other uses reads", async () => {
    const text = `export func f(n: u32) -> u32 {
  let total = n
  total += 1
  total = total * 2
  if total == 4 { return 0 }
  return total
}
`
    const s = server()
    await s.open(uri, text)
    const highlights = s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('total == 4'))
    expect(highlights.map(at)).toEqual(['1:6:write', '2:2:write', '3:2:write', '3:10:read', '4:5:read', '5:9:read'])
  })

  test("a variant pattern before an = is read, not written", async () => {
    const text = 'enum Color { Red, Grey(u8) }\ntype Point = (x: i32)\nfunc mk(a: i32) -> Point => Point(a)\nfunc f(c: Color) -> u8 => if let Red = c {\n  0\n} elif let Grey(_) = c {\n  1\n}\n'
    const s = server()
    await s.open(uri, text)
    expect(s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('Red = c')).map(at)).toEqual(['0:13:write', '3:33:read'])
    expect(s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('Grey(_)')).map(at)).toEqual(['0:18:write', '5:11:read'])
    expect(s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('Point =>')).map(at)).toEqual(['1:5:write', '2:19:read', '2:28:read'])
  })

  test("a type's name before an = is read, and each name a pattern assignment assigns is written", async () => {
    const text = 'type Point = (x: i32, y: i32)\nfunc dm(a: u32) -> (u32, u32) => (a, a)\nexport func f(n: u32) -> u32 {\n  let p: Point = Point(1, 2)\n  let q: u32 = 0\n  let r: u32 = 0\n  (q, r) = dm(n)\n  (q, r) = dm(n)\n  return q + r\n}\n'
    const s = server()
    await s.open(uri, text)
    expect(s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('Point =')).map(at)).toEqual(['0:5:write', '3:9:read', '3:17:read'])
    expect(s.at<Highlight[]>('onDocumentHighlight', uri, text, text.indexOf('q: u32')).map(at)).toEqual(['4:6:write', '6:3:write', '7:3:write', '8:9:read'])
    const target = text.indexOf('q, r)')
    expect(s.at<{ contents: { value: string } }>('onHover', uri, text, target)?.contents.value).toBe('```encantis\nlet q: u32\n```')
  })

  test('a builtin has none', async () => {
    const s = server()
    const text = 'func f(x: f32) -> f32 => sqrt(x)\n'
    await s.open(uri, text)
    expect(s.at('onDocumentHighlight', uri, text, text.indexOf('sqrt'))).toBeNull()
  })
})

// A struct's field has references and highlights, from where it is declared
// and from each place that names it (#734)
describe("a struct's field: references and highlights", () => {
  type Place = { uri: string; range: { start: { line: number; character: number } }; kind?: number }
  const at = (p: Place) => `${p.range.start.line}:${p.range.start.character}`
  const marked = (p: Place) => `${at(p)}${p.kind === 3 ? ' write' : ''}`
  const text = `type P = (x: i32, y: i32)
type Q = (x: i32, y: i32)
export func f(p: *mut P, q: Q) -> i32 {
  p.x = q.x
  p.x += 1
  let (x:, y: b) = p.*
  let r = P(x: x, y: b)
  return r.x + b
}
func split(n: u32) -> (tens: u32, ones: u32) {
  tens = n / 10
  ones = n % 10
}
export func g() -> u32 => split(42).ones
`
  async function open() {
    const s = server()
    await s.open(uri, text)
    expect(s.sent.get(uri)).toEqual([])
    const ask = (name: string, find: string, plus: number, includeDeclaration = true) => s.at<Place[] | null | Promise<Place[]>>(name, uri, text, text.indexOf(find) + plus, { context: { includeDeclaration } })
    return { s, references: async (find: string, plus: number, all = true) => (await ask('onReferences', find, plus, all))?.map(at), highlights: (find: string, plus: number) => (ask('onDocumentHighlight', find, plus) as Place[] | null)?.map(marked) }
  }

  test('every place that names it, and none of another struct', async () => {
    const { references, highlights } = await open()
    const X = ['0:10', '3:4', '4:4', '5:7', '6:12', '7:11']
    for (const [find, plus] of [['x: i32', 0], ['p.x =', 2], ['p.x +=', 2], ['x: x', 0], ['r.x', 2]] as const) {
      expect(await references(find, plus)).toEqual(X)
      expect(await references(find, plus, false)).toEqual(X.slice(1))
      expect(highlights(find, plus)).toEqual(['0:10 write', '3:4 write', '4:4 write', '5:7', '6:12', '7:11'])
    }
    expect(await references('q.x', 2)).toEqual(['1:10', '3:10'])
    // A shorthand is its variable's too, which is what it is asked as
    expect(await references('x:, y: b', 0)).toEqual(['5:7', '6:15'])
  })

  test('a named result is a variable of its function and a field of its calls', async () => {
    const { references, highlights } = await open()
    for (const [find, plus] of [['ones: u32', 0], ['ones = n', 0], [').ones', 2]] as const) {
      expect(await references(find, plus)).toEqual(['9:34', '11:2', '13:36'])
      expect(await references(find, plus, false)).toEqual(['11:2', '13:36'])
      expect(highlights(find, plus)).toEqual(['9:34 write', '11:2 write', '13:36'])
    }
  })

  test("another file's field: its places in every file, and where each declares it", async () => {
    const lib = 'export func split(n: u32) -> (tens: u32, ones: u32) {\n  tens = n / 10\n  ones = n % 10\n}\n'
    const main = 'import "./lib" "split" func split(n: u32) -> (tens: u32, ones: u32)\nfunc g(n: u32) -> u32 {\n  let s = split(n)\n  return s.ones + split(7).ones\n}\nexport func go() -> u32 => g(5)\n'
    const s = server({ readFile: async (path) => (path === pathOf('file:///project/lib.ents') ? lib : null) })
    await s.open(uri, main)
    expect(s.sent.get(uri)).toEqual([])
    const ask = async (includeDeclaration: boolean) => (await s.at<Promise<Place[]>>('onReferences', uri, main, main.indexOf('s.ones') + 2, { context: { includeDeclaration } })).map((p) => `${p.uri.replace(/^.*\//, '')} ${at(p)}`)
    // lib.ents's use too, and the import that writes it (#739)
    const uses = ['lib.ents 2:2', 'shapes.ents 3:11', 'shapes.ents 3:27']
    expect(await ask(false)).toEqual(uses)
    expect(await ask(true)).toEqual(['lib.ents 0:41', 'lib.ents 2:2', 'shapes.ents 0:57', 'shapes.ents 3:11', 'shapes.ents 3:27'])
  })
})

describe('inlay hints', () => {
  const text = `type Point = (x: i32, y: i32)
def three = 3
func scale(p: Point, by: i32) -> Point => Point(p.x * by, p.y * by)
export func f(n: u32) -> i32 {
  let p = scale(Point(1, 2), 2)
  let q: Point = scale(p, three)
  for i in n {
    let j = i * 2
  }
  return p.x + q.y
}
`
  type Hint = { position: { line: number; character: number }; label: string }
  // The lines with their hints written in, as ⟨label⟩
  async function hinted(source: string, edited = source, range?: { start: { line: number; character: number }; end: { line: number; character: number } }) {
    const s = server()
    await s.open(uri, source)
    if (edited !== source) await s.change(uri, edited)
    const lines = edited.split('\n')
    const hints = s.ask<Hint[]>('onInlayHint', { textDocument: { uri }, range: range ?? { start: { line: 0, character: 0 }, end: { line: lines.length, character: 0 } } })
    for (const h of [...hints].sort((a, b) => b.position.line - a.position.line || b.position.character - a.position.character)) {
      const line = lines[h.position.line]
      lines[h.position.line] = `${line.slice(0, h.position.character)}⟨${h.label}⟩${line.slice(h.position.character)}`
    }
    return lines.filter((l) => l.includes('⟨')).map((l) => l.trim())
  }

  test('the type of a name bound with none written, and the parameter of a literal argument', async () => {
    expect(await hinted(text)).toEqual([
      'let p⟨: Point⟩ = scale(Point(1, 2), ⟨by:⟩2)',
      'for i⟨: u32⟩ in n {',
      'let j⟨: u32⟩ = i * 2',
    ])
  })

  test('a part by field, an if let, an elif let, a global and a data have one too, and hover says the same', async () => {
    const source = `enum Shape { Dot, Box(w: u16, h: u16), Pair(u8, u8) }
global start = 7
data table = [1:u64, 2]
export func f(s: Shape, x: u8) -> u32 {
  let (t:, s: v) = (t: x, s: 1:u16)
  if let Box(w:, h: tall) = s { return w + tall + t + v }
  elif let Pair(l, r) = s { return (l + r) as u32 }
  return start as u32 + table[0] to u32
}
`
    expect(await hinted(source)).toEqual([
      'global start⟨: i32⟩ = 7',
      'data table⟨: *[2]u64⟩ = [1:u64, 2]',
      'let (t:⟨u8⟩, s: v⟨: u16⟩) = (t: x, s: 1:u16)',
      'if let Box(w:⟨u16⟩, h: tall⟨: u16⟩) = s { return w + tall + t + v }',
      'elif let Pair(l⟨: u8⟩, r⟨: u8⟩) = s { return (l + r) as u32 }',
    ])
    const s = server()
    await s.open(uri, source)
    const hover = (word: string) => s.at<{ contents: { value: string } }>('onHover', uri, source, source.indexOf(word)).contents.value.split('\n')[1]
    expect(['start =', 'v)', 'tall)', 'l,'].map(hover)).toEqual(['global start: i32', 'let v: u16', 'let tall: u16', 'let l: u8'])
  })

  test('a name after a comment that says it has its hint where it is declared', async () => {
    const source = `data // bytes
 bytes = [1:u8, 2]
export func f() -> u32 {
  let s: u32 = 0
  for ix, // elem
    elem in bytes { s += elem }
  return s
}
export func g(p: (x: u8)) -> u8 {
  let (x /* : */ :) = p
  return x
}
`
    expect(await hinted(source)).toEqual(['bytes⟨: *[2]u8⟩ = [1:u8, 2]', 'for ix⟨: u32#2⟩, // elem', 'elem⟨: u8⟩ in bytes { s += elem }', 'let (x /* : */ :⟨u8⟩) = p'])
  })

  test("an enum of another module is shown by this module's name for it, or written out", async () => {
    const lib = 'file:///ws/en.ents'
    const main = 'file:///ws/main.ents'
    const libText = 'enum Secret { A, B }\nexport func first() -> Secret => A\nexport func all(s: []Secret) -> []Secret => s\n'
    // (Secret is another type here, Other the same as Local; a field's name
    // with a capital in it is no type's)
    const mainText = 'enum Local { A, B }\ntype Other = Local\ntype Secret = i32\nimport "./en" "first" func first() -> Local\nimport "./en" "all" func all(s: []Local) -> []Local\nexport func f(s: []Local) -> bool {\n  let q = first()\n  let r = all(s)\n  let pair = (myField: q, n: 1)\n  return pair.myField == A && r.len > 0\n}\n'
    const files = new Map([[pathOf(lib) as string, libText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [lib, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(main, mainText)
    const labels = s.ask<{ label: string }[]>('onInlayHint', { textDocument: { uri: main }, range: { start: { line: 0, character: 0 }, end: { line: 12, character: 0 } } })
    expect(labels.map((h) => h.label)).toEqual([': Local', ': []Local', ': (myField: Local, n: i32)'])
  })

  test("a generic type is named as this module writes it, not by another module's names", async () => {
    const lib = 'file:///ws/box.ents'
    const main = 'file:///ws/main.ents'
    const libText = 'type Secret = (x: u8)\nexport func Box(comptime T: type) -> type => (item: T)\nexport func make() -> Box(Secret) => (item: (x: 1))\n'
    const mainText = 'type Local = (x: u8)\ntype Secret = i32\nimport "./box" "Box" func Box(comptime T: type) -> type\nimport "./box" "make" func make() -> Box(Local)\nexport func f() -> u8 {\n  let v = make()\n  return v.item.x\n}\n'
    const files = new Map([[pathOf(lib) as string, libText], [pathOf(main) as string, mainText]])
    const s = server({ findFiles: async () => [lib, main], readFile: async (path) => files.get(path) ?? null })
    await s.open(main, mainText)
    const labels = s.ask<{ label: string }[]>('onInlayHint', { textDocument: { uri: main }, range: { start: { line: 0, character: 0 }, end: { line: 9, character: 0 } } })
    expect(labels.map((h) => h.label)).toEqual([': Box(Local)'])
  })

  test('only in the lines asked for', async () => {
    expect(await hinted(text, text, { start: { line: 6, character: 0 }, end: { line: 7, character: 0 } })).toEqual(['for i⟨: u32⟩ in n {'])
  })

  // Written by its names, a type that refers to itself was expanded forever.
  test('a type that refers to itself', async () => {
    const recursive = `type Node = (next: ?*Node, v: u32)
type Even = (odd: ?*Odd, v: u32)
type Odd = (even: ?*Even, v: u32)
export func f(n: *Node, e: *Even) -> u32 {
  let m = n.next
  let o = e.odd
  return n.v
}
`
    expect(await hinted(recursive)).toEqual(['let m⟨: ?*Node⟩ = n.next', 'let o⟨: ?*Odd⟩ = e.odd'])
  })

  test('none in a declaration that does not parse yet', async () => {
    const edited = text.replace('  return p.x + q.y', '  return p.x + (q.y')
    expect(await hinted(text, edited)).toEqual([])
  })
})

describe('refused values, clashes and left-out declarations in the editor', () => {
  const hoverAt = (s: ReturnType<typeof server>, file: string, text: string, offset: number) =>
    s.at<{ contents: { value: string } } | null>('onHover', file, text, offset)?.contents.value.replace(/```\w*\n?/g, '').trim() ?? null
  // The semantic tokens of a document, each as line:col and its type (or,
  // with field 4, its modifiers)
  const tokensOf = async (s: ReturnType<typeof server>, file: string, field = 3) => {
    const { data } = (await s.ask<Promise<{ data: number[] }> | { data: number[] }>('tokens', { textDocument: { uri: file } })) as { data: number[] }
    const out = new Map<string, number>()
    let line = 0
    let col = 0
    for (let i = 0; i < data.length; i += 5) {
      line += data[i]
      col = data[i] === 0 ? col + data[i + 1] : data[i + 1]
      out.set(`${line + 1}:${col + 1}`, data[i + field])
    }
    return out
  }

  test('a refused def, data or global hovers with no type, and so is listed', async () => {
    const file = 'file:///ws/rf.ents'
    const text = 'global gg = -true\ndef dv = Red\nenum Color { Red, Grey(b: u8) }\ndata dk = -true\nexport func f() -> u32 {\n  let e = dv\n  let m = dk\n  return 0\n}\nfunc u(p: Nope) -> Nope => p\nexport func w() -> u32 => u(1)\n'
    const s = server()
    await s.open(file, text)
    expect(hoverAt(s, file, text, text.indexOf('dv ='))).toBe('def dv')
    expect(hoverAt(s, file, text, text.indexOf('= dv') + 2)).toBe('def dv')
    expect(hoverAt(s, file, text, text.indexOf('dk ='))).toBe('data dk')
    expect(hoverAt(s, file, text, text.indexOf('= dk') + 2)).toBe('data dk')
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri: file } })
    expect(symbols.filter((d) => ['gg', 'dv', 'dk'].includes(d.name)).map((d) => [d.name, d.detail ?? ''])).toEqual([['gg', ''], ['dv', ''], ['dk', '']])
    const help = s.at<SignatureHelp>('onSignatureHelp', file, text, text.indexOf('u(1)') + 2)
    expect(help.signatures[0].label).toBe('u(p: Nope) -> Nope')
  })

  // A test's own function, a function and a generic a test imports, and a
  // nested function have signature help, as the module's functions do (12.4)
  test('signature help at a call of a function a test declares or imports', async () => {
    const file = 'file:///ws/sh.ents'
    const text = 'export func m(a: u32) -> u32 {\n  func twice(x: u32) -> u32 => x * 2\n  return twice(a)\n}\ntest "t" {\n  import "env" "probe" func probe(v: u32, w: u32)\n  func helper(x: u32, y: u64) -> u32 => x\n  probe(1, 2)\n  assert helper(1, 2) == 1\n}\n'
    const s = server()
    await s.open(file, text)
    const label = (call: string) => s.at<SignatureHelp>('onSignatureHelp', file, text, text.indexOf(call) + call.length).signatures[0].label
    expect(label('helper(1, ')).toBe('helper(x: u32, y: u64) -> u32')
    expect(label('probe(1, ')).toBe('probe(v: u32, w: u32)')
    expect(label('twice(')).toBe('twice(x: u32) -> u32')
  })

  test('a comptime value parameter is a parameter, a comptime function parameter a function', async () => {
    const file = 'file:///ws/ct.ents'
    const text = 'func ap(comptime f: (x: u32) -> u32, comptime n: u32, x: u32) -> u32 => f(x) + n\nfunc inc(x: u32) -> u32 => x + 1\nexport func g(x: u32) -> u32 => ap(inc, 2, x)\n'
    const s = server()
    await s.open(file, text)
    const tokens = await tokensOf(s, file)
    expect([tokens.get('1:18'), tokens.get('1:47'), tokens.get('1:73'), tokens.get('1:80')]).toEqual([1, 2, 1, 2])
  })

  test('a variant whose name an earlier declaration has is shown as its enum\'s where it is declared', async () => {
    const file = 'file:///ws/cv.ents'
    const text = 'enum A { Red }\nenum B { Blue(x: u8), Red(r: u8) }\nexport func f(b: B) -> u32 => if let Red(r) = b { r as u32 } else { 0 }\n'
    const s = server()
    await s.open(file, text)
    const red = text.indexOf('Red(r: u8)')
    expect(hoverAt(s, file, text, red)).toBe('variant Red: (r: u8) -> B = 1')
    expect((await tokensOf(s, file)).get('2:23')).toBe((await tokensOf(s, file)).get('2:10'))
    // a declaration, as Blue's is; Red in the pattern is not one
    const modifiers = await tokensOf(s, file, 4)
    expect([modifiers.get('2:23'), modifiers.get('2:10'), modifiers.get('3:38')]).toEqual([1, 1, 0])
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri: file } })
    const b = symbols.find((d) => d.name === 'B')
    expect(b?.children?.map((c) => [c.name, c.detail])).toEqual([['Blue', '(x: u8) -> B'], ['Red', '(r: u8) -> B']])
  })

  test('an enum or a type declared second declares nothing: nothing is answered at its name', async () => {
    const file = 'file:///ws/lo.ents'
    const text = 'enum Q { A, B(n: u8) }\nenum Q { C }\ntype Q = (n: u8)\nexport func f(q: Q) -> u32 => if let A = q { 1 } elif let B(n:) = q { n as u32 }\n'
    const s = server()
    await s.open(file, text)
    for (const at of [text.indexOf('Q { C'), text.indexOf('Q = (')]) {
      expect(hoverAt(s, file, text, at)).toBeNull()
      expect(s.at('onDefinition', file, text, at)).toBeNull()
      expect(s.at<unknown[] | null>('onReferences', file, text, at, { context: { includeDeclaration: true } }) ?? []).toEqual([])
    }
  })

  test('a rename that only moves the place an error already has says, or the name it says, adds no error', async () => {
    const file = 'file:///ws/rp.ents'
    const text = 'export func f(k: u32) -> u32 {\n  let kz = 1 let b = k let b = 2\n  return b\n}\n'
    const s = server()
    await s.open(file, text)
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', file, text, text.indexOf('kz'), { newName: 'kzz' })
    expect(applied(text, edit, file)).toContain('let kzz = 1')
    const colors = 'enum A { Red, Green(g: u8) }\nenum B { Red(r: u8), Green }\nexport func k() -> B => Red(1)\n'
    const other = 'file:///ws/cv1.ents'
    await s.open(other, colors)
    const renamed = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', other, colors, colors.indexOf('Red'), { newName: 'Rouge' })
    expect(applied(colors, renamed, other)).toBe('enum A { Rouge, Green(g: u8) }\nenum B { Red(r: u8), Green }\nexport func k() -> B => Rouge(1)\n')
  })

  test('a variant whose name an earlier declaration has is not renamed where a module that imports its enum takes it apart', async () => {
    const lib = 'file:///ws/lib.ents'
    const use = 'file:///ws/use.ents'
    const libText = 'type Text = u32\nenum Json { None, Number(f64), Text(s: []u8) }\nexport func num(x: f64) -> Json => Number(x)\n'
    const useText = 'import "./lib.ents" "num" func num(x: f64) -> Json\nexport func val(x: f64) -> u32 => if let None = num(x) { 0 } elif let Number(n) = num(x) { n to u32 } elif let Text(s:) = num(x) { s.len } else { 0 }\n'
    const files = new Map([[pathOf(lib) as string, libText], [pathOf(use) as string, useText]])
    const s = server({ findFiles: async () => [lib, use], readFile: async (path) => files.get(path) ?? null })
    await s.open(lib, libText)
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, libText.indexOf('Text(s'), { newName: 'Txt' })).rejects.toThrow(
      "renamed to 'Txt', use.ents, which uses this module, would not check: Json has no variant 'Text'",
    )
  })

  test('a rename whose new clash is at another declaration is refused, though the program has one of the old name', async () => {
    const file = 'file:///ws/rc.ents'
    const text = 'global count: u32 = 0\nglobal count: u32 = 1\nexport global total: u32 = 5\nexport func bump() -> u32 {\n  count = count + 1\n  return count\n}\n'
    const s = server()
    await s.open(file, text)
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', file, text, text.indexOf('count'), { newName: 'total' })).rejects.toThrow(
      "renamed to 'total', the program would not check: 'total' is already declared",
    )
    const local = 'export func f() -> u32 {\n  let x: u32 = 1\n  let x: u32 = 2\n  let y: u32 = 3\n  return y + x\n}\n'
    const other = 'file:///ws/rc2.ents'
    await s.open(other, local)
    await expect(s.at<Promise<WorkspaceEdit>>('onRenameRequest', other, local, local.indexOf('x:'), { newName: 'y' })).rejects.toThrow(
      "the program would not check: 'y' is already declared in this scope (first declared at 2:7)",
    )
  })

  test('a rename to a name the error already says for another thing goes through', async () => {
    // `argument 1 of 'n' ...: n is a comptime value parameter` is the
    // program's error, renamed, though its other n is the parameter's
    const file = 'file:///ws/pn.ents'
    const text = 'func idf(comptime n: u32) -> u32 => n\nexport func f(x: u32) -> u32 => idf(x)\n'
    const s = server()
    await s.open(file, text)
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', file, text, text.indexOf('idf'), { newName: 'n' })
    expect(edit.changes?.[file]?.length).toBe(2)
  })

  test('a rename at a shorthand whose value has an error goes through, the error said where the shorthand is', async () => {
    // `P(x:, y:)` written out as `P(x: z, y:)` or `P(w: x, y:)`: the error
    // of the field's value, at the shorthand, is the program's own
    const file = 'file:///ws/sh.ents'
    const text = 'type P = (x: u32, y: u32)\nexport func f(x: bool, y: u32) -> u32 {\n  let p: P = P(x:, y:)\n  return p.y\n}\n'
    const s = server()
    await s.open(file, text)
    const param = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', file, text, text.indexOf('x: bool'), { newName: 'z' })
    expect(param.changes?.[file]?.map((e) => e.newText)).toEqual(['z', ' z'])
    const field = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', file, text, text.indexOf('x: u32'), { newName: 'w' })
    expect(field.changes?.[file]?.map((e) => e.newText)).toEqual(['w', 'w: x'])
  })

  test('a single result field with an unknown type in hover and signature help', async () => {
    const file = 'file:///ws/result.ents'
    const text = 'func u(p: u32) -> (r: Nope) => p\nfunc f() { u(1) }'
    const s = server()
    await s.open(file, text)
    const call = text.indexOf('u(1)')
    expect(hoverAt(s, file, text, call)).toBe('func u(p: u32) -> (r: Nope)')
    expect(s.at<SignatureHelp>('onSignatureHelp', file, text, call + 2).signatures[0].label).toBe('u(p: u32) -> (r: Nope)')
  })

  test('a function with a type that did not resolve hovers as written at a call too', async () => {
    const file = 'file:///ws/sc.ents'
    const text = 'func u(p: Nope) -> Nope => p\nexport func f() -> u32 {\n  let r1 = u(1)\n  return 0\n}\n'
    const s = server()
    await s.open(file, text)
    expect(hoverAt(s, file, text, text.indexOf('u(1)'))).toBe('func u(p: Nope) -> Nope')
  })

  test('at a call it is the function the call means that hovers as written', async () => {
    // A method call, a plain call, an instance of a generic, and a test's
    // own function
    const file = 'file:///ws/sm.ents'
    const text = 'func v(a: u32, b: Nope) -> u32 => a\nfunc w(a: u32, b: Nope2) -> u32 => a\nfunc gen(comptime T: type, x: T, y: Nope) -> T => x\nfunc u(p: Nope) -> u32 => 0\nexport func f(z: u32) -> u32 => z.v(3) + w(z, 1) + gen(z, 1) + u(1)\ntest "t" {\n  func tu(q: Nope3, r: u32) -> u32 => r\n  assert tu(1, 2) == 2\n}\n'
    const s = server()
    await s.open(file, text)
    expect(hoverAt(s, file, text, text.indexOf('v(3)'))).toStartWith('func v(a: u32, b: Nope) -> u32\n')
    expect(hoverAt(s, file, text, text.indexOf('w(z, 1)'))).toBe('func w(a: u32, b: Nope2) -> u32')
    expect(hoverAt(s, file, text, text.indexOf('gen(z, 1)'))).toStartWith('func gen(x: u32, y: Nope) -> u32\n')
    expect(hoverAt(s, file, text, text.indexOf('tu(1, 2)'))).toBe('func tu(q: Nope3, r: u32) -> u32\n\nnested in `test "t"`')
  })

  test('a generic type declared second answers nothing at its name, and is listed with no type', async () => {
    const file = 'file:///ws/lg.ents'
    const text = 'func G(comptime U: type) -> type => (v: U)\nfunc G(comptime U: type) -> type => (w: U)\nenum Q { A }\nenum Q { B }\nexport func h(z: G(u32), q: Q) -> u32 => z.v\n'
    const s = server()
    await s.open(file, text)
    const second = text.indexOf('G(comptime', 10)
    expect(hoverAt(s, file, text, second)).toBeNull()
    expect(s.at('onDefinition', file, text, second)).toBeNull()
    expect(s.at<unknown[] | null>('onReferences', file, text, second, { context: { includeDeclaration: true } }) ?? []).toEqual([])
    const symbols = s.ask<DocumentSymbol[]>('onDocumentSymbol', { textDocument: { uri: file } })
    expect(symbols.filter((d) => d.name === 'G' || d.name === 'Q').map((d) => d.detail ?? '')).toEqual(['(comptime U: type) -> type => (v: U)', '', 'enum { A }', ''])
  })
})

describe('completion', () => {
  // Opens the text, edits it to the text with | taken out, and completes at |
  async function complete(edited: string) {
    const s = server()
    await s.open(uri, SHAPES)
    const at = edited.indexOf('|')
    const text = edited.replace('|', '')
    await s.change(uri, text)
    const items = s.at<CompletionItem[]>('onCompletion', uri, text, at)
    const signature = s.at<SignatureHelp | null>('onSignatureHelp', uri, text, at)
    return { labels: items.map((i) => i.label), items, signature }
  }

  test('a result and a late let are offered inside their block', async () => {
    const { labels } = await complete('func f() -> (total: u32) {\n  let n: u32\n  |total = 2\n}')
    expect(labels).toContain('total')
    expect(labels).toContain('n')
  })

  test('conversion keywords are offered everywhere and documented after an operand', async () => {
    const { items } = await complete(SHAPES.replace('  return w * h', '  return w |'))
    for (const label of ['as', 'to', 'asbits', 'within']) {
      expect(items.find(item => item.label === label)?.documentation).toBeTruthy()
    }
    const { labels } = await complete(SHAPES.replace('  return w * h', '  return |'))
    for (const label of ['as', 'to', 'asbits', 'within']) expect(labels).toContain(label)
  })

  test('names in a function being written: its own first, then the module, builtins, types and keywords', async () => {
    const { items } = await complete(SHAPES.replace('  return w * h', '  let z = |\n  return w * h'))
    const sorted = [...items].sort((a, b) => (a.sortText ?? '').localeCompare(b.sortText ?? '')).map((i) => i.label)
    expect(sorted.slice(0, 4)).toEqual(['h', 'k', 'p', 'w'])
    for (const name of ['origin', 'scale', 'len2', 'Point', 'log', 'sqrt', 'u32', 'while']) expect(sorted).toContain(name)
    // Not another function's own names
    expect(sorted).not.toContain('by')
  })

  test('_ binds nothing, and is no name to complete', async () => {
    const bound = SHAPES.replace('  return w * h', '  let (_, q) = (1, 2)\n  for _ in 3 {}\n  return w * h + q')
    const s = server()
    await s.open(uri, bound)
    const edited = bound.replace('  return w * h + q', '  let z = |\n  return w * h + q')
    const text = edited.replace('|', '')
    await s.change(uri, text)
    const labels = s.at<CompletionItem[]>('onCompletion', uri, text, edited.indexOf('|')).map((i) => i.label)
    expect(labels).toContain('q')
    expect(labels).not.toContain('_')
  })

  test('the members of what is before a point', async () => {
    const { items } = await complete(SHAPES.replace('  return w * h', '  let z = p.|\n  return w * h'))
    expect(items.map((i) => [i.label, i.detail])).toEqual([
      ['x', 'i32'],
      ['y', 'i32'],
      // Functions called as methods, p.len2() being len2(p)
      ['len2', '(p: Point) -> i32'],
      ['shift', '(p: *mut Point, by: i32)'],
      ['area', '(p: Point, k: i32) -> i32'],
    ])
    // Through a pointer, of a local written on a line not yet checked, and
    // of a global
    expect((await complete(SHAPES.replace('  p.x += by', '  p.|'))).labels.slice(0, 2)).toEqual(['x', 'y'])
    expect((await complete(SHAPES.replace('  return w * h', '  let q = origin\n  let z = q.|\n  return w * h'))).labels.slice(0, 2)).toEqual(['x', 'y'])
    expect((await complete(SHAPES.replace('  return w * h', '  let z = origin.|\n  return w * h'))).labels.slice(0, 2)).toEqual(['x', 'y'])
  })

  // Completed in a text of its own, edited to the text with | taken out
  async function completeIn(base: string, edited: string) {
    const s = server()
    await s.open(uri, base)
    const at = edited.indexOf('|')
    const text = edited.replace('|', '')
    await s.change(uri, text)
    return s.at<CompletionItem[]>('onCompletion', uri, text, at)
  }
  const GENERIC = `func Pair(comptime T: type) -> type => (a: T, b: T)
func make(comptime T: type, x: T) -> Pair(T) => Pair(T)(x, x)
func second(comptime T: type, p: Pair(T)) -> T => p.b
type A = (x: i32)
type B = (x: f64)
func fa(a: A) -> i32 => a.x
func fb(b: B) -> f64 => b.x
export func f(n: u32, t: (i32, i32), q: *mut A) -> u32 {
  let v = make(u32, n)
  if n > 3 {
    let inner = 1
  }
  return second(v) + fa(q.*) as u32
}
`

  test('a local of a block that has closed is not offered, one of the block it is in is', async () => {
    const after = await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = |\n  return second'))
    expect(after.map((i) => i.label)).not.toContain('inner')
    expect(after.map((i) => i.label)).toContain('v')
    const within = await completeIn(GENERIC, GENERIC.replace('    let inner = 1', '    let inner = 1\n    let z = |'))
    expect(within.map((i) => i.label)).toContain('inner')
  })

  test('the name an if let binds is offered in its branch, and not in the branches after it', async () => {
    const base = `export func f(o: ?*u32, n: u32) -> u32 {
  if let found = o {
    return found.*
  } elif n > 2 {
    return 1
  } else {
    return 0
  }
}
`
    const at = (line: string) => completeIn(base, base.replace(line, `    let z = |\n${line}`)).then((items) => items.map((i) => i.label))
    expect(await at('    return found.*')).toContain('found')
    for (const line of ['    return 1', '    return 0']) {
      const labels = await at(line)
      expect(labels).toContain('n')
      expect(labels).not.toContain('found')
    }
  })

  test('after a point: unnamed fields by position, .* and the type puns of a pointer', async () => {
    const tuple = await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = t.|\n  return second'))
    expect(tuple.map((i) => [i.label, i.detail]).slice(0, 2)).toEqual([['0', 'i32'], ['1', 'i32']])
    const pointer = (await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = q.|\n  return second'))).map((i) => i.label)
    expect(pointer.slice(0, 2)).toEqual(['x', '*'])
    expect(pointer).toContain('u32')
    // A view keeps the extent of what it reads: shown as the checker types it
    const detail = (await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = q.|\n  return second'))).find((i) => i.label === 'u8')?.detail
    expect(detail).toBe('*mut [4]u8: the memory read as u8')
    expect(pointer).not.toContain('bool')
    // A value is no memory to read as another type.
    expect((await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = t.|\n  return second'))).map((i) => i.label)).not.toContain('u32')
  })

  test("a local given a generic's result, on a line not yet checked", async () => {
    const items = await completeIn(GENERIC, GENERIC.replace('  return second', '  let w = make(u32, n)\n  let z = w.|\n  return second'))
    expect(items.map((i) => [i.label, i.detail])).toEqual([
      ['a', 'u32'],
      ['b', 'u32'],
      ['second', '(p: Pair(T)) -> T'],
    ])
  })

  test("methods of a struct, not of another with fields of the same names", async () => {
    const labels = (await completeIn(GENERIC, GENERIC.replace('  return second', '  let z = q.|\n  return second'))).map((i) => i.label)
    expect(labels).toContain('fa')
    expect(labels).not.toContain('fb')
  })

  test('nothing in a comment, a string or a number', async () => {
    expect((await complete(SHAPES.replace('  return w * h', '  // p.|\n  return w * h'))).labels).toEqual([])
    expect((await complete(SHAPES.replace('  return w * h', '  let s = "p.|"\n  return w * h'))).labels).toEqual([])
    expect((await complete(SHAPES.replace('  return w * h', '  let f = 1.|\n  return w * h'))).labels).toEqual([])
  })

  test('signature help: the parameter of the argument written, past a receiver', async () => {
    const call = await complete(SHAPES.replace('  return w * h', '  shift(&mut origin, |\n  return w * h'))
    expect(call.signature?.signatures[0].label).toBe('shift(p: *mut Point, by: i32)')
    expect(call.signature?.activeParameter).toBe(1)
    const method = await complete(SHAPES.replace('  return w * h', '  let z = p.area(|\n  return w * h'))
    expect(method.signature?.activeParameter).toBe(1)
    const builtin = await complete(SHAPES.replace('  return w * h', '  let m = min(w, |\n  return w * h'))
    expect(builtin.signature?.signatures[0].label).toBe('min(a: T, b: T) -> T')
  })
})

describe('a fixed array after a point', () => {
  const head = `type In = (w: [4]u8, z: u32)
type Grid = (n: u32, a: [2][3]u16, inn: In, b: [2]In, flags: [4]bool, p: *[4]u32)
func f(g: *Grid, m: *mut Grid, v: Grid, gs: []mut Grid, i: u32#2) {
`
  // The u8 and u32 views offered after a chain
  async function views(chain: string): Promise<(string | undefined)[]> {
    const s = server()
    await s.open(uri, `${head}  \n}\n`)
    const text = `${head}  ${chain}.\n}\n`
    await s.change(uri, text)
    const items = s.at<CompletionItem[]>('onCompletion', uri, text, text.indexOf(`${chain}.\n`) + chain.length + 1)
    return ['u8', 'u32'].map((name) => items.find((i) => i.label === name)?.detail?.split(':')[0])
  }

  // In memory it is viewed through its address, as writable as it is there (#434)
  test.each([
    ['g.a', '*[12]u8', '*[3]u32'],
    ['m.a', '*mut [12]u8', '*mut [3]u32'],
    ['m.a[1]', '*mut [6]u8', '*mut [1]u32'],
    ['m.a[i]', '*mut [6]u8', '*mut [1]u32'],
    ['m.inn.w', '*mut [4]u8', '*mut [1]u32'],
    ['g.b[i].w', '*[4]u8', '*[1]u32'],
    ['gs[0].a', '*mut [12]u8', '*mut [3]u32'],
    ['m.*.a', '*mut [12]u8', '*mut [3]u32'],
    // (bools are read as bytes, and not written)
    ['m.flags', '*[4]u8', '*[1]u32'],
    ['m.p', '*[16]u8', '*[4]u32'],
    ['m.p.*', '*[16]u8', '*[4]u32'],
  ])('%s is viewed where it lies', async (chain, u8, u32) => {
    expect(await views(chain)).toEqual([u8, u32])
  })

  test.each(['v.a', 'v.a[1]', 'v.inn.w', 'm.inn', 'm.n'])('%s has no views', async (chain) => {
    expect(await views(chain)).toEqual([undefined, undefined])
  })
})

// After a range, what the slice has is offered, not what an element has, and
// what the checker takes there: nothing is read of a range that may be none,
// nor of any other optional (#736)
describe('a range after a point', () => {
  const before = `import "./lib" "half" func half(n: u32) -> u32
type P = (x: i32, y: i32)
type Grid = (rows: [4][3]u8, n: u32)
func count(ps: []P) -> u32 => ps.len
func wipe(ps: []mut P) { ps[..] = (0, 0) }
func first(ps: ?[]P) -> i32 => if let p = (ps ?? [])[0] { p.x } else { 0 }
func top(comptime T: type, xs: ?[]T) -> u32 => (xs ?? []).len
func f(s: []P, p: *mut [8]P, m: [*]P, w: *[8]u32, g: *mut Grid, z: *[!]u8, o: ?*P, i: u32, j: u32, k: u32#4) {
`
  const CHAINS = ['p[1..3]', 'p[..]', 's[..]', 'm[..i]', 'p[k..]', 'p[..k]', 'w[1..3]', 'g.rows[1..]', 'g.rows[1][..2]', 's[i..]', 's[..4]', 's[i..j]', 'p[i..]', 'p[k..3]', 's[s[..2 - 2].len..]', 's', 'o', 'p[1]', 'p[1].x', 'z[..2]']
  const METHODS = ['count', 'wipe', 'first']
  const MEMBERS = ['x', 'y', '*', 'len', 'ptr', 'u8', 'u32', ...METHODS]

  async function offered(line: string, chain: string, parsedFirst = true) {
    const s = server()
    const whole = (l: string) => `${before}${line}${l}\n}\n`
    await s.open(uri, parsedFirst ? whole(chain) : whole(''))
    const text = whole(`${chain}.`)
    await s.change(uri, text)
    return s.at<CompletionItem[]>('onCompletion', uri, text, text.lastIndexOf(`${chain}.\n`) + chain.length + 1)
  }
  // (a method is written as a call)
  const taken = (line: string, chain: string) =>
    MEMBERS.filter((m) => {
      const source = `${before}${line}  let q = ${chain}.${m}${METHODS.includes(m) ? '()' : ''}\n}\n`.replace('let q = ' + chain + '.wipe', chain + '.wipe')
      return typecheck(parse(source).module as Module, { source }).errors.length === 0
    })

  test.each(CHAINS)('%s. offers what the checker takes', async (chain) => {
    for (const parsedFirst of [true, false]) {
      const items = (await offered('', chain, parsedFirst)).map((i) => i.label)
      expect(MEMBERS.filter((m) => items.includes(m))).toEqual(taken('', chain))
    }
  })

  // (this pins that the cases above are of both kinds)
  test('a range has the members of a slice, and one that may be none only what takes that', async () => {
    const labels = async (line: string, chain: string) => (await offered(line, chain)).filter((i) => MEMBERS.includes(i.label)).map((i) => i.label).sort()
    expect(await labels('', 'p[1..3]')).toEqual(['count', 'first', 'len', 'ptr', 'u32', 'u8', 'wipe'])
    expect(await labels('', 's[i..j]')).toEqual(['first'])
    expect(await labels('', 'o')).toEqual([])
    // What was compared before it says that it fits
    expect(await labels('  assert i <= j && j <= s.len\n  ', 's[i..j]')).toEqual(['count', 'first', 'len', 'ptr', 'u32', 'u8'])
    const views = (await offered('', 'g.rows[1..]')).find((i) => i.label === 'u8')
    expect(views?.detail).toStartWith('[]mut u8')
  })
})

// A function of a slice is a method of what is given as one: a slice, and
// the array a pointer reaches. One of any element, `xs: []T`, is where the
// elements are of T's class
describe('the functions that take a slice, after a point', () => {
  const head = `type P = (x: i32, y: i32)
func top(comptime T: type, xs: []T) -> u32 => xs.len
func wipe(comptime T: type, xs: []mut T) -> u32 => xs.len
func big(comptime T: ord, xs: []T) -> u32 => xs.len
func sum(comptime T: int, xs: []T) -> u32 => xs.len
func opt(comptime T: type, xs: ?[]T) -> u32 => (xs ?? []).len
func by(comptime T: type, xs: []T, n: u32) -> u32 => xs.len + n
func nest(comptime T: type, xs: [][]T) -> u32 => xs.len
func plain(xs: []P) -> u32 => xs.len
func change(xs: []mut P) -> u32 => xs.len
`
  const METHODS = ['top', 'wipe', 'big', 'sum', 'opt', 'by', 'plain', 'change']
  const TYPES = ['[]P', '[]mut P', '?[]P', '*[8]P', '*mut [8]P', '*[4][3]u8', '[]u32', '[]mut f32', '*[4]u32', '[]bool', '[]*P', '[][]u8', '[4]u32', '[*]P', '*[!]u8', '*P', '?*[8]P', 'P']

  test.each(TYPES)('a %s has those the checker takes', async (type) => {
    const whole = (line: string) => `${head}func f(v: ${type}) {\n  ${line}\n}\n`
    const s = server()
    await s.open(uri, whole(''))
    const text = whole('v.')
    await s.change(uri, text)
    const items = s.at<CompletionItem[]>('onCompletion', uri, text, text.indexOf('  v.') + 4).map((i) => i.label)
    const taken = METHODS.filter((m) => {
      const source = whole(`let q = v.${m}(${m === 'by' ? '1' : ''})`)
      return typecheck(parse(source).module as Module, { source }).errors.length === 0
    })
    expect(METHODS.filter((m) => items.includes(m))).toEqual(taken)
    // (this pins that some of each are taken)
    if (type === '*mut [8]P') expect(taken).toEqual(['top', 'wipe', 'opt', 'by', 'plain', 'change'])
    if (type === '[]u32') expect(taken).toEqual(['top', 'big', 'sum', 'opt', 'by'])
    if (type === '?[]P') expect(taken).toEqual(['opt'])
    if (type === '*P') expect(taken).toEqual([])
  })
})

describe('a builtin where it is called', () => {
  const source = `func text(s: *[!]u32) -> []u32 => cstr(s)
func size(s: *[!]u16) -> u32 => cstr_len(s)
func bits(x: u64, y: u8) -> u32 => (clz(x) as u32) + popcnt(y)
func wide(x: f32, y: f64) -> f64 => max(x, y)
func least(a: u32, b: u32#8) -> u32 => min(a, b)
func seen(p: *mut [8]u8) -> *mut [2]u32 => view(u32, p)
func chain(x: f32) -> f32 => x.sqrt()
func root(comptime T: float, x: T) -> T => trunc(x)
func alone(comptime T: float, x: T) -> T => ceil(x)
export func go(a: f32, b: f64) -> f64 => root(a) + root(b)
`
  // Its signature is that of the operands' types, not one for all (#420)
  test.each([
    ['cstr(', '(z: *[!]u32) -> []u32'],
    ['cstr_len(', '(z: *[!]u16) -> u32'],
    ['clz(', '(x: u64) -> u8'],
    ['popcnt(', '(x: u8) -> u8'],
    ['max(', '(a: f64, b: f64) -> f64'],
    ['min(', '(a: u32, b: u32) -> u32#8'],
    ['view(', '(u32, p: *mut [8]u8) -> *mut [2]u32'],
    ['sqrt(', '(x: f32) -> f32'],
    ['trunc(', '(x: T) -> T'],
    ['ceil(', '(x: T) -> T'],
  ])('%s', async (call, signature) => {
    const s = server()
    await s.open(uri, source)
    expect(s.sent.get(uri)?.filter((d) => !d.message.includes('never used'))).toEqual([])
    const name = call.slice(0, -1)
    const hover = s.at<{ contents: { value: string } }>('onHover', uri, source, source.indexOf(call))
    expect(hover.contents.value).toContain(`builtin ${name}${signature}\n`)
    const help = s.at<SignatureHelp>('onSignatureHelp', uri, source, source.indexOf(call) + call.length)
    expect(help.signatures[0].label).toBe(`${name}${signature}`)
  })

  test('while the call is written, the signature for any operand', async () => {
    const s = server()
    await s.open(uri, source)
    const text = `${source}func next(x: u64) -> u8 => clz(`
    await s.change(uri, text)
    expect(s.at<SignatureHelp>('onSignatureHelp', uri, text, text.length).signatures[0].label).toBe('clz(x: T) -> u8')
  })

  test('a name every object has is no builtin', async () => {
    const s = server()
    const text = 'func go() -> u32 => constructor(1)\n'
    await s.open(uri, text)
    expect(s.at<SignatureHelp | null>('onSignatureHelp', uri, text, text.indexOf('1)'))).toBeNull()
    expect(s.at<unknown>('onHover', uri, text, text.indexOf('constructor'))).toBeNull()
  })

  test('a function of the name is that function', async () => {
    const s = server()
    const own = 'func sqrt(n: u32) -> u32 => n\nexport func go() -> u32 => sqrt(4)\n'
    await s.open(uri, own)
    expect(s.at<{ contents: { value: string } }>('onHover', uri, own, own.indexOf('sqrt(4')).contents.value).toContain('func sqrt(n: u32) -> u32')
    expect(s.at<SignatureHelp>('onSignatureHelp', uri, own, own.indexOf('4)')).signatures[0].label).toBe('sqrt(n: u32) -> u32')
  })
})

// A folder of files on the platform the tests run on, by their paths in it:
// its URI (on Windows with a drive), and a server that reads them
const ws = `${uriOf(pathOf('file:///w') as string)}/`
const serverOf = (texts: Record<string, string>) => {
  const at = new Map(Object.keys(texts).map((name) => [pathOf(`${ws}${name}`) as string, name]))
  return server({ readFile: async (path) => texts[at.get(path) ?? ''] ?? null, findFiles: async () => Object.keys(texts).map((name) => `${ws}${name}`) })
}

// A brand is its module's own, and another module uses it by importing it,
// writing its declaration again (reference 2.13)
describe('a brand across modules', () => {
  const texts: Record<string, string> = {
    'ropes.ents': 'export type RopeId = brand u32\nexport func new_rope() -> RopeId => 7\n',
    'main.ents': 'import "./ropes" (\n  "RopeId" type RopeId = brand u32\n  "new_rope" func new_rope() -> RopeId\n)\nexport func f() -> RopeId => new_rope()\n',
    'other.ents': 'import "./ropes" "RopeId" type Rope = brand u32\nexport func g(r: Rope) -> Rope => r\n',
  }
  const [ropes, main, other] = ['ropes.ents', 'main.ents', 'other.ents'].map((name) => `${ws}${name}`)
  const shown = (refs: { uri: string; range: { start: { line: number; character: number } } }[]) => refs.map((p) => `${p.uri.slice(ws.length)} ${p.range.start.line}:${p.range.start.character}`)

  test('is renamed where it is declared, and in each import of it: the name it is exported by, and the name an importer gives it where that is the same', async () => {
    const s = serverOf(texts)
    await s.open(ropes, texts['ropes.ents'])
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', ropes, texts['ropes.ents'], texts['ropes.ents'].indexOf('RopeId'), { newName: 'Rope' })
    expect(applied(texts['ropes.ents'], edit, ropes)).toBe('export type Rope = brand u32\nexport func new_rope() -> Rope => 7\n')
    expect(applied(texts['main.ents'], edit, main)).toBe(texts['main.ents'].replaceAll('RopeId', 'Rope'))
    expect(applied(texts['other.ents'], edit, other)).toBe(texts['other.ents'].replace('"RopeId"', '"Rope"'))
  })

  test('is found in each module that imports it, and defined where it is declared', async () => {
    const s = serverOf(texts)
    await s.open(ropes, texts['ropes.ents'])
    const refs = await s.at<Promise<Parameters<typeof shown>[0]>>('onReferences', ropes, texts['ropes.ents'], texts['ropes.ents'].indexOf('RopeId'), { context: { includeDeclaration: true } })
    expect(shown(refs).sort()).toEqual(['main.ents 1:16', 'main.ents 2:32', 'main.ents 4:19', 'other.ents 0:31', 'other.ents 1:17', 'other.ents 1:26', 'ropes.ents 0:12', 'ropes.ents 1:26'])
    await s.open(main, texts['main.ents'])
    const declared = { uri: ropes, range: { start: { line: 0, character: 12 }, end: { line: 0, character: 18 } } }
    expect(s.at<unknown>('onDefinition', main, texts['main.ents'], texts['main.ents'].indexOf('"RopeId"'))).toEqual(declared)
    expect(s.at<unknown>('onDefinition', main, texts['main.ents'], texts['main.ents'].indexOf('RopeId = brand'))).toEqual(declared)
    const hover = s.at<{ contents: { value: string } } | null>('onHover', main, texts['main.ents'], texts['main.ents'].indexOf('RopeId =>'))
    const own = s.at<{ contents: { value: string } } | null>('onHover', ropes, texts['ropes.ents'], texts['ropes.ents'].indexOf('RopeId =>'))
    // (as it is declared, in either)
    expect([own?.contents.value, hover?.contents.value]).toEqual(['```encantis\ntype RopeId = brand u32\n```', '```encantis\ntype RopeId = brand u32\n```'])
  })
})

// A type and an enum are exported by their names, an enum's variants by
// theirs, and a pattern names a variant with no import (reference 7.1)
describe('an exported enum across modules', () => {
  const texts: Record<string, string> = {
    'shapes.ents': 'export type Point = (x: f32, y: f32)\nexport enum Shape { Dot, Circle(at: Point), Path([]Point) }\nexport func dot() -> Shape => Dot\n',
    'main.ents': 'import "./shapes" ("Point" "Shape" "Circle" "dot")\nexport func f(p: Point) -> f32 => if let Circle(at) = Circle(p) { at.x } elif let Dot = dot() { 1.0 } else { 0.0 }\n',
    'mid.ents': 'import "./shapes" ("Shape" "Dot")\nexport func make() -> Shape => Dot\n',
    'far.ents': 'import "./mid" ("make")\nexport func g() -> u32 => if let Path(ps) = make() { ps.len } elif let Dot = make() { 1 } else { 0 }\n',
    'apart.ents': 'enum Mine { Dot, Path }\nexport func h(m: Mine) -> bool => m == Dot || m == Path\n',
  }
  const shapes = `${ws}shapes.ents`
  const far = `${ws}far.ents`

  test('it, its variants and a type are renamed where they are declared, imported, and named by a pattern', async () => {
    const s = serverOf(texts)
    await s.open(shapes, texts['shapes.ents'])
    for (const [name, files] of [['Point', 1], ['Shape', 2], ['Circle', 1], ['Path', 1], ['Dot', 3]] as const) {
      const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', shapes, texts['shapes.ents'], texts['shapes.ents'].indexOf(name), { newName: 'Other' })
      const others = Object.keys(texts).filter((file) => file !== 'apart.ents')
      for (const file of others) expect(applied(texts[file], edit, `${ws}${file}`)).toBe(texts[file].replace(new RegExp(`\\b${name}\\b`, 'g'), 'Other'))
      expect(others.filter((file) => file !== 'shapes.ents' && texts[file] !== applied(texts[file], edit, `${ws}${file}`)).length).toBe(files)
      expect(applied(texts['apart.ents'], edit, `${ws}apart.ents`)).toBe(texts['apart.ents'])
    }
  })

  test('a variant is found from a pattern that names it with no import, and refused a rename there', async () => {
    const s = serverOf(texts)
    const text = texts['far.ents']
    await s.open(far, text)
    const at = texts['shapes.ents'].split('\n')[1].indexOf('Path')
    expect(s.at<unknown>('onDefinition', far, text, text.indexOf('Path'))).toEqual({ uri: shapes, range: { start: { line: 1, character: at }, end: { line: 1, character: at + 4 } } })
    const refs = await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', far, text, text.indexOf('Dot'), { context: { includeDeclaration: true } })
    const all = ['far.ents 1', 'main.ents 1', 'mid.ents 0', 'mid.ents 1', 'shapes.ents 1', 'shapes.ents 2']
    expect(refs.map((r) => `${r.uri.slice(ws.length)} ${r.range.start.line}`).sort()).toEqual(all)
    // (from an import of it too)
    const mid = `${ws}mid.ents`
    await s.open(mid, texts['mid.ents'])
    for (const at of [texts['mid.ents'].indexOf('Dot'), texts['mid.ents'].lastIndexOf('Dot')]) {
      const found = await s.at<Promise<typeof refs>>('onReferences', mid, texts['mid.ents'], at, { context: { includeDeclaration: true } })
      expect(found.map((r) => `${r.uri.slice(ws.length)} ${r.range.start.line}`).sort()).toEqual(all)
    }
    await expect((async () => s.at<Promise<unknown>>('onRenameRequest', far, text, text.indexOf('Dot'), { newName: 'Other' }))()).rejects.toThrow('rename it where it is declared')
  })

  test('a field is renamed where an import that does not write it ties two structs', async () => {
    for (const tie of ['import "./b" "Q" type R = P', 'import "./b" "q" func q() -> P']) {
      const files: Record<string, string> = {
        'a.ents': 'export type P = (x: u32)\n',
        'b.ents': 'export type Q = (x: u32)\nexport func q() -> Q => Q(1)\n',
        'main.ents': `import "./a" ("P")\n${tie}\n`,
      }
      const s = serverOf(files)
      for (const from of ['a.ents', 'b.ents']) {
        await s.open(`${ws}${from}`, files[from])
        const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', `${ws}${from}`, files[from], files[from].indexOf('x:'), { newName: 'wide' })
        for (const file of Object.keys(files)) expect(applied(files[file], edit, `${ws}${file}`)).toBe(files[file].replace('x:', 'wide:'))
      }
    }
  })

  test('an enum that is not exported is no export of its name, nor is a variant of it', async () => {
    const files: Record<string, string> = {
      'lib.ents': 'enum Local { Dot, Path }\nexport "Local" func local() -> u32 => 2\nexport "Dot" func dot() -> u32 => 1\nexport func make() -> Local => Dot\n',
      'main.ents': 'import "./lib" ("Local" func l() -> u32 "Dot" func d() -> u32 "make")\nexport func f() -> u32 => l() + if let Dot = make() { d() } else { 0 }\n',
    }
    const s = serverOf(files)
    const lib = `${ws}lib.ents`
    await s.open(lib, files['lib.ents'])
    const renamed = async (name: string) => {
      const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, files['lib.ents'], files['lib.ents'].indexOf(name), { newName: 'Other' })
      return ['lib.ents', 'main.ents'].map((file) => applied(files[file], edit, `${ws}${file}`))
    }
    expect(await renamed('Local')).toEqual([files['lib.ents'].replace('enum Local', 'enum Other').replace('-> Local', '-> Other'), files['main.ents']])
    expect(await renamed('Dot')).toEqual([files['lib.ents'].replace('{ Dot', '{ Other').replace('=> Dot', '=> Other'), files['main.ents'].replace('let Dot', 'let Other')])
    // The function exported by the variant's name is found apart from it
    const refs = await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', lib, files['lib.ents'], files['lib.ents'].indexOf('dot()'), { context: { includeDeclaration: true } })
    expect(refs.map((r) => `${r.uri.slice(ws.length)} ${r.range.start.line}`).sort()).toEqual(['lib.ents 2', 'main.ents 0', 'main.ents 1'])
  })

  test("a field is renamed where an import writes one module's type as another's", async () => {
    const files: Record<string, string> = {
      'a.ents': 'export type P = (x: u32)\n',
      'b.ents': 'export type Q = (x: u32)\nexport func q() -> Q => Q(1)\n',
      'main.ents': 'import "./a" ("P")\nimport "./b" "Q" type R = P\nimport "./b" "q" func q() -> P\nexport func f(p: P, r: R) -> u32 => p.x + r.x + q().x\n',
    }
    const s = serverOf(files)
    for (const from of ['a.ents', 'b.ents']) {
      await s.open(`${ws}${from}`, files[from])
      const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', `${ws}${from}`, files[from], files[from].indexOf('x:'), { newName: 'wide' })
      for (const file of Object.keys(files)) expect(applied(files[file], edit, `${ws}${file}`)).toBe(files[file].replace(/\bx\b/g, 'wide'))
    }
  })

  test('is not renamed to a name an importer has', async () => {
    const taken: Record<string, string> = { ...texts, 'main.ents': `${texts['main.ents']}type Taken = u32\n` }
    const s = serverOf(taken)
    await s.open(shapes, taken['shapes.ents'])
    await expect((async () => s.at<Promise<unknown>>('onRenameRequest', shapes, taken['shapes.ents'], taken['shapes.ents'].indexOf('Circle'), { newName: 'Taken' }))()).rejects.toThrow("'Circle' can't be renamed to 'Taken'")
  })
})

// A def is imported as the constant it is where it is declared (reference 7.1)
describe('a def across modules', () => {
  const texts: Record<string, string> = {
    'blocks.ents': 'func is(b: u8) -> bool => b == stone\nexport def stone = 2\n',
    'main.ents': 'import "./blocks" (\n  "stone" def stone\n)\nexport func f() -> u8 => stone + stone\n',
    'other.ents': 'import "./blocks" "stone" def rock\nexport def wall = rock + 1\n',
  }
  const [blocks, main, other] = ['blocks.ents', 'main.ents', 'other.ents'].map((name) => `${ws}${name}`)

  test('is renamed where it is declared, and in each import of it', async () => {
    const s = serverOf(texts)
    await s.open(blocks, texts['blocks.ents'])
    const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', blocks, texts['blocks.ents'], texts['blocks.ents'].indexOf('stone = 2'), { newName: 'granite' })
    expect(applied(texts['blocks.ents'], edit, blocks)).toBe('func is(b: u8) -> bool => b == granite\nexport "stone" def granite = 2\n')
    expect(applied(texts['main.ents'], edit, main)).toBe(texts['main.ents'].replaceAll('stone', 'granite').replace('"granite"', '"stone"'))
    // (exported by its old name, as a function is, so one with a name of its own stays)
    expect(applied(texts['other.ents'], edit, other)).toBe(texts['other.ents'])
  })

  test('is found from its import and its uses, with its value', async () => {
    const s = serverOf(texts)
    const text = texts['main.ents']
    await s.open(main, text)
    const declared = { uri: blocks, range: { start: { line: 1, character: 11 }, end: { line: 1, character: 16 } } }
    expect(s.at<unknown>('onDefinition', main, text, text.indexOf('"stone"'))).toEqual(declared)
    expect(s.at<unknown>('onDefinition', main, text, text.indexOf('stone\n'))).toEqual(declared)
    // (each use in its own type, as of a def of the file)
    for (const [at, type] of [[text.indexOf('stone\n'), '2'], [text.indexOf('stone +'), 'u8'], [text.lastIndexOf('stone'), 'u8']] as const) {
      expect(s.at<{ contents: { value: string } } | null>('onHover', main, text, at)?.contents.value).toBe(`\`\`\`encantis\ndef stone: ${type} = 2\n\`\`\``)
    }
    const refs = await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', main, text, text.indexOf('stone +'), { context: { includeDeclaration: true } })
    expect(refs.filter((r) => r.uri === main).map((r) => `${r.range.start.line}:${r.range.start.character}`).sort()).toEqual(['1:14', '3:25', '3:33'])
  })
})

// The name alone is what the other file exports, under its own name (7.1)
describe('names imported alone', () => {
  const texts: Record<string, string> = {
    'lib.ents': 'export def stone = 2\nexport type RopeId = brand u32\nexport func new_rope(n: u32) -> RopeId => 7\nexport func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nexport func Vec(comptime T: type) -> type => (ptr: [*]T, len: u32)\nexport global ticks: u32 = 1\n',
    'main.ents': 'import "./lib" ("stone" "RopeId" "new_rope" "larger" "Vec" "ticks")\nexport func f(v: *Vec(u8)) -> RopeId => new_rope(stone + larger(ticks, v.len))\n',
  }
  const [lib, main] = ['lib.ents', 'main.ents'].map((name) => `${ws}${name}`)
  const text = texts['main.ents']
  const NAMES = ['stone', 'RopeId', 'new_rope', 'larger', 'Vec', 'ticks']

  test('show their declarations, in the import and at each use, and are defined where they are declared', async () => {
    const s = serverOf(texts)
    await s.open(main, text)
    const shown = (at: number) => s.at<{ contents: { value: string } } | null>('onHover', main, text, at)?.contents.value.split('\n')[1]
    expect(NAMES.map((name) => shown(text.indexOf(`"${name}"`) + 1))).toEqual([
      'def stone: 2 = 2',
      'type RopeId = brand u32',
      'func new_rope(n: u32) -> RopeId',
      'func larger(comptime T: ord, a: T, b: T) -> T',
      'type Vec = (comptime T: type) -> type => (ptr: [*]T, len: u32)',
      'global ticks: u32',
    ])
    for (const name of NAMES) {
      const from = texts['lib.ents'].indexOf(`${name}`)
      const line = texts['lib.ents'].slice(0, from).split('\n').length - 1
      // (a use is defined at its import, which is defined in the other file)
      for (const [at, uri, on] of [[text.indexOf(`"${name}"`) + 1, lib, line], [text.lastIndexOf(name), main, 0]] as const) {
        const found = s.at<{ uri: string; range: { start: { line: number } } }>('onDefinition', main, text, at)
        expect([name, found?.uri, found?.range.start.line]).toEqual([name, uri, on])
      }
      const refs = await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', main, text, text.lastIndexOf(name), { context: { includeDeclaration: true } })
      const [quoted, use] = [text.indexOf(`"${name}"`) + 1, text.lastIndexOf(name) - text.indexOf('\n') - 1]
      expect([name, refs.filter((r) => r.uri === main).map((r) => `${r.range.start.line}:${r.range.start.character}`).sort()]).toEqual([name, [`0:${quoted}`, `1:${use}`]])
    }
  })

  test('show what a global is, as one imported with its type does, from a source module or the host', async () => {
    const both = 'import "./lib" ("ticks" "ticks" global count: u32)\nimport "env" "size" global size: (w: i32, h: i32)\nexport func f() -> u32 => ticks + count + (size.w as u32)\n'
    const s = serverOf({ ...texts, 'main.ents': both })
    await s.open(main, both)
    const shown = (at: number) => s.at<{ contents: { value: string } } | null>('onHover', main, both, at)?.contents.value.split('\n')[1]
    expect(['"ticks"', 'count:', 'size:', 'ticks +', 'count +', 'size.w'].map((of) => shown(both.indexOf(of) + (of.startsWith('"') ? 1 : 0)))).toEqual([
      'global ticks: u32',
      'global count: u32',
      'global size: (w: i32, h: i32)',
      'global ticks: u32',
      'global count: u32',
      'global size: (w: i32, h: i32)',
    ])
  })

  test('are renamed only where they are exported: a brand everywhere, any other thing in its file', async () => {
    const s = serverOf(texts)
    await s.open(main, text)
    await s.open(lib, texts['lib.ents'])
    for (const name of NAMES) {
      await expect((async () => s.at<Promise<unknown>>('onRenameRequest', main, text, text.lastIndexOf(name), { newName: name === name.toLowerCase() ? 'other' : 'Other' }))()).rejects.toThrow(`'${name}' is imported by its name alone`)
    }
    const brand = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, texts['lib.ents'], texts['lib.ents'].indexOf('RopeId'), { newName: 'Rope' })
    expect(applied(texts['lib.ents'], brand, lib)).toBe(texts['lib.ents'].replaceAll('RopeId', 'Rope'))
    expect(applied(text, brand, main)).toBe(text.replaceAll('RopeId', 'Rope'))
    const def = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, texts['lib.ents'], texts['lib.ents'].indexOf('stone'), { newName: 'granite' })
    expect(applied(texts['lib.ents'], def, lib)).toBe(texts['lib.ents'].replace('def stone', '"stone" def granite'))
    expect(applied(text, def, main)).toBe(text)
  })

  test('are found in a file that is not open: its calls and uses, and none of a local of the name', async () => {
    const files = {
      'lib.ents': 'export func add(a: u32, b: u32) -> u32 => a + b\n',
      'main.ents': 'import "./lib" ("add")\nfunc two() -> u32 => add(1, 1)\nfunc own(add: u32) -> u32 => add + 1\nexport func go() -> u32 { let add = 2  return own(add) + two() }\n',
    }
    const s = serverOf(files)
    await s.open(lib, files['lib.ents'])
    type Item = { name: string }
    const [item] = await s.at<Promise<Item[]>>('prepare', lib, files['lib.ents'], files['lib.ents'].indexOf('add'))
    const calls = async () => (await s.ask<Promise<{ from: Item; fromRanges: unknown[] }[]>>('incoming', { item })).map((c) => `${c.from.name} ${c.fromRanges.length}`)
    expect(await calls()).toEqual(['two 1'])
    const refs = await s.at<Promise<{ uri: string; range: { start: { line: number; character: number } } }[]>>('onReferences', lib, files['lib.ents'], files['lib.ents'].indexOf('add'), { context: { includeDeclaration: false } })
    expect(refs.map((r) => `${r.uri.slice(ws.length)} ${r.range.start.line}:${r.range.start.character}`)).toEqual(['main.ents 0:17', 'main.ents 1:21'])
    // (and once its text is another)
    files['main.ents'] = files['main.ents'].replace('add(1, 1)', 'add(1, 1) + add(2, 2)')
    expect(await calls()).toEqual(['two 2'])
  })

  test('are found once the file that broke the program is mended, and hints stay where the file is checked without the other', async () => {
    const files: Record<string, string> = {
      'lib.ents': 'export func add(a: u32, b: u32) -> u32 => a + b\n',
      'broken.ents': 'export def one = \n',
      'main.ents': 'import "./lib" ("add")\nimport "./broken" ("one")\nfunc two() -> u32 => add(1, 1)\n',
    }
    const s = serverOf(files)
    await s.open(lib, files['lib.ents'])
    const [item] = await s.at<Promise<{ name: string }[]>>('prepare', lib, files['lib.ents'], files['lib.ents'].indexOf('add'))
    const calls = async () => (await s.ask<Promise<{ from: { name: string } }[]>>('incoming', { item })).map((c) => c.from.name)
    expect(await calls()).toEqual([])
    files['broken.ents'] = 'export def one = 1\n'
    expect(await calls()).toEqual(['two'])
    // Without the other file, what does not depend on it is known all the same
    for (const imported of ['("stone")', '"stone" def stone']) {
      const text = `import "./gone" ${imported}\nfunc f(p: (x: u32)) -> u32 => p.x + 1\n`
      const lone = serverOf({ 'main.ents': text })
      await lone.open(main, text)
      expect(lone.at<{ contents: { value: string } } | null>('onHover', main, text, text.indexOf('x + 1'))?.contents.value).toContain('u32')
    }
  })

  test('a brand is renamed where a file imports it alone and under another name', async () => {
    const both = 'import "./lib" ("RopeId" type Other = brand u32 "RopeId")\nexport func f(a: RopeId) -> Other => a\n'
    for (const open of [true, false]) {
      const s = serverOf({ ...texts, 'main.ents': both })
      if (open) await s.open(main, both)
      await s.open(lib, texts['lib.ents'])
      const brand = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, texts['lib.ents'], texts['lib.ents'].indexOf('RopeId'), { newName: 'Rope' })
      expect(applied(both, brand, main)).toBe(both.replaceAll('RopeId', 'Rope'))
    }
  })

  test('a brand is not renamed to a name that a file importing it alone has', async () => {
    const s = serverOf({ ...texts, 'main.ents': `${text}type Rope = u8\n` })
    await s.open(lib, texts['lib.ents'])
    await expect((async () => s.at<Promise<unknown>>('onRenameRequest', lib, texts['lib.ents'], texts['lib.ents'].indexOf('RopeId'), { newName: 'Rope' }))()).rejects.toThrow('main.ents imports it by its name alone')
  })
})

describe('call hierarchy', () => {
  const files: Record<string, string> = {
    'lib.ents': `export func twice(comptime T: ord, x: T, y: T) -> T => if x > y { x } else { y }
export func pick(comptime T: type, comptime before: (T, T) -> bool, a: T, b: T) -> T {
  func of(first: bool) -> T => if first { a } else { b }
  return of(before(a, b))
}
export func less(a: u32, b: u32) -> bool => small(a) && a < b
func small(a: u32) -> bool => a < 9
`,
    'main.ents': `import "env" ("log" func log(x: i32))
import "./lib" (
  "twice" func larger(comptime T: ord, x: T, y: T) -> T
  "pick" func pick(comptime T: type, comptime before: (T, T) -> bool, a: T, b: T) -> T
  "less" func less(a: u32, b: u32) -> bool
)
func outer(n: u32) -> u32 {
  func inner(k: u32) -> u32 => if k == 0 { n } else { inner(k - 1) }
  log(1)
  return inner(n).larger(3).pick(less, 2)
}
export func go() -> u32 => pick(u32, less, outer(1), outer(2))
test "t" {
  func helper() -> u32 => go()
  assert helper() == go()
}
`,
    // A name of its own for the import, and a declaration that does not parse yet
    'more/third.ents': 'import "../lib" ("less" func lt(a: u32, b: u32) -> bool)\nfunc has(k: u32) -> bool => lt(k, 1) || k.lt(2)\nfunc bad( {\n',
    // A less of its own, and an import of a file that is not lib
    'other.ents': 'import "./main" ("go" func go() -> u32)\nfunc less() -> u32 => go()\nfunc more() -> u32 => less()\n',
  }
  type Item = { name: string; detail?: string; uri: string; selectionRange: { start: { line: number; character: number } } }
  const shown = (i: Item) => `${i.uri.slice(ws.length)}:${i.selectionRange.start.line + 1} ${i.name}`
  const main = `${ws}main.ents`

  async function at(name: string, texts = files) {
    const s = serverOf(texts)
    const text = texts['main.ents']
    await s.open(main, text)
    const items = await s.at<Promise<Item[] | null>>('prepare', main, text, text.indexOf(name))
    const item = items?.[0]
    type Calls = Promise<{ from: Item; to: Item; fromRanges: { start: { line: number; character: number } }[] }[]>
    const list = async (way: 'incoming' | 'outgoing') => item && (await s.ask<Calls>(way, { item })).map((c) => `${shown(c.from ?? c.to)} at ${c.fromRanges.map((r) => `${r.start.line + 1}:${r.start.character + 1}`).join(' ')}`)
    return { s, item, incoming: await list('incoming'), outgoing: await list('outgoing') }
  }

  test("a function's callers and what it calls, its nested function's calls apart", async () => {
    const { item, incoming, outgoing } = await at('outer(n')
    expect(item && [shown(item), item.detail]).toEqual(['main.ents:7 outer', '(n: u32) -> u32'])
    expect(incoming).toEqual(['main.ents:12 go at 12:44 12:54'])
    expect(outgoing).toEqual(['main.ents:1 log at 9:3', 'main.ents:8 inner at 10:10', 'lib.ents:1 twice at 10:19', 'lib.ents:2 pick at 10:29', 'lib.ents:6 less at 10:34'])
    const inner = await at('inner(k:')
    expect(inner.incoming).toEqual(['main.ents:8 inner at 8:55', 'main.ents:7 outer at 10:10'])
  })

  test('the callers of a function in every file that imports it, also those that give it to a generic', async () => {
    const { item, incoming, outgoing } = await at('less, 2')
    expect(item && shown(item)).toBe('lib.ents:6 less')
    expect(incoming).toEqual(['main.ents:7 outer at 10:34', 'main.ents:12 go at 12:38', 'more/third.ents:2 has at 2:29 2:43'])
    expect(outgoing).toEqual(['lib.ents:7 small at 6:45'])
    // The same from the import, by the name exported and the name it has here
    expect((await at('"less"')).incoming).toEqual(incoming)
    expect((await at('less(a')).incoming).toEqual(incoming)
  })

  test("a generic's callers, also as a method, and the calls in its body", async () => {
    expect((await at('larger(3)')).incoming).toEqual(['main.ents:7 outer at 10:19'])
    expect((await at('pick(u32')).outgoing).toEqual(['lib.ents:3 of at 4:10'])
  })

  test('a test calls functions, and is called by none', async () => {
    expect((await at('go() -> u32 =>')).incoming).toEqual(['main.ents:14 helper at 14:27', 'main.ents:13 test "t" at 15:22', 'other.ents:2 less at 2:23'])
    const { incoming, outgoing } = await at('"t"')
    expect([incoming, outgoing]).toEqual([[], ['main.ents:14 helper at 15:10', 'main.ents:12 go at 15:22']])
  })

  test('a host function is the import; what is no function has none', async () => {
    expect((await at('log(1)')).incoming).toEqual(['main.ents:7 outer at 9:3'])
    expect((await at('n: u32')).item).toBeUndefined()
  })

  test('a method of a value whose type another file declares', async () => {
    const texts = {
      'main.ents': 'export func less(comptime T: ord, a: T, b: T) -> bool => a < b\n',
      'box.ents': 'export func Box(comptime T: type) -> type => (v: T)\nexport func open(comptime T: type, b: *Box(T)) -> T => b.v\n',
      'use.ents': `import "./main" ("less" func less(comptime T: ord, a: T, b: T) -> bool)
import "./box" (
  "Box" func Box(comptime T: type) -> type
  "open" func open(comptime T: type, b: *Box(T)) -> T
)
func field(b: *Box(u32)) -> bool => b.v.less(1)
func result(b: *Box(u32)) -> bool => b.open().less(2)
func plain(n: u32) -> bool => n.less(3)
`,
    }
    // (use.ents is checked on its own, which does not say what b.v is)
    expect((await at('less(comptime', texts)).incoming).toEqual(['use.ents:6 field at 6:41', 'use.ents:7 result at 7:47', 'use.ents:8 plain at 8:33'])
  })

  // VS Code writes %28 for a parenthesis and %3A for a drive's colon, where
  // the server writes them as they are: the file is the same one
  for (const open of [['main.ents'], ['main.ents', 'lib.ents', 'more/third.ents']]) {
    test(`a client that writes its addresses its own way, with ${open.join(', ')} open`, async () => {
      const root = `${uriOf(pathOf('file:///w(x)') as string)}/`
      const asClient = (uri: string) => uri.replace(/\(/g, '%28').replace(/\)/g, '%29').replace(/(?<=\/[a-z]):/, '%3A')
      expect(asClient(root)).not.toBe(root)
      const at = new Map(Object.entries(files).map(([name, text]) => [pathOf(`${root}${name}`) as string, text]))
      const s = server({ readFile: async (path) => at.get(path) ?? null, findFiles: async () => Object.keys(files).map((name) => asClient(`${root}${name}`)) })
      for (const name of open) await s.open(asClient(`${root}${name}`), files[name as keyof typeof files])
      const text = files['main.ents']
      const prepare = async (find: string) => {
        const [item] = (await s.at<Promise<Item[]>>('prepare', asClient(`${root}main.ents`), text, text.indexOf(find))) ?? []
        return { ...item, uri: asClient(item.uri) }
      }
      const calls = async (way: 'incoming' | 'outgoing', item: Item) =>
        (await s.ask<Promise<{ from?: Item; to?: Item }[]>>(way, { item })).map((c) => (c.from ?? c.to) as Item).map((i) => `${asClient(i.uri).slice(asClient(root).length)} ${i.name}`)
      expect(await calls('incoming', await prepare('less, 2'))).toEqual(['main.ents outer', 'main.ents go', 'more/third.ents has'])
      expect(await calls('outgoing', await prepare('less, 2'))).toEqual(['lib.ents small'])
      expect(await calls('outgoing', await prepare('outer(n'))).toEqual(['main.ents log', 'main.ents inner', 'lib.ents twice', 'lib.ents pick', 'lib.ents less'])
    })
  }

  test('a file changed since is read again', async () => {
    const texts = { ...files }
    const { s, item } = await at('less, 2', texts)
    texts['more/third.ents'] = 'import "../lib" ("less" func lt(a: u32, b: u32) -> bool)\n\nfunc now() -> bool => lt(1, 2)\n'
    const callers = await s.ask<Promise<{ from: Item }[]>>('incoming', { item })
    expect(callers.map((c) => shown(c.from))).toEqual(['main.ents:7 outer', 'main.ents:12 go', 'more/third.ents:3 now'])
  })
})

describe('a name files share', () => {
  const texts: Record<string, string> = {
    'lib.ents': `export func add(a: u32, b: u32) -> u32 => a + b
export func Box(comptime T: type) -> type => (v: T)
export global limit: u32 = 9
func twice(a: u32) -> u32 => add(a, a)
`,
    'one.ents': `import "./lib" (
  "add" func add(a: u32, b: u32) -> u32
  "Box" func Box(comptime T: type) -> type
  "limit" global limit: u32
)
func f(b: *Box(u32)) -> u32 => add(b.v, limit).add(1)
`,
    // Another name for it, and the new name taken
    'sub/two.ents': 'import "../lib" ("add" func plus2(a: u32, b: u32) -> u32)\nfunc g() -> u32 => plus2(1, 2)\n',
    'three.ents': 'import "./lib" ("add" func add(a: u32, b: u32) -> u32)\nfunc sum(n: u32) -> u32 => add(n, n)\n',
    // Its own add, of another file
    'four.ents': 'import "./other" ("add" func add(a: u32) -> u32)\nfunc h() -> u32 => add(1)\n',
    'other.ents': 'export func add(a: u32) -> u32 => a\n',
    // Imported again in a test
    // A method of a value whose type is another file's: known in its program
    'six.ents': `import "./lib" (
  "add" func add(a: u32, b: u32) -> u32
  "Box" func Box(comptime T: type) -> type
)
func k(b: *Box(u32)) -> u32 => b.v.add(2)
`,
    'five.ents': 'import "./lib" ("add" func add(a: u32, b: u32) -> u32)\ntest "t" {\n  import "./lib" ("add" func add(a: u32, b: u32) -> u32)\n  assert add(1, 2) == 3\n}\n',
  }
  const open = async (...names: string[]) => {
    const s = serverOf(texts)
    for (const name of names) await s.open(`${ws}${name}`, texts[name])
    const ask = (name: string, find: string, request: string, more: object) => {
      const text = texts[name]
      return s.at<Promise<unknown>>(request, `${ws}${name}`, text, text.indexOf(find), more)
    }
    const references = async (name: string, find: string, includeDeclaration = true) => {
      const found = (await ask(name, find, 'onReferences', { context: { includeDeclaration } })) as { uri: string; range: { start: { line: number; character: number }; end: { character: number } } }[]
      const by: Record<string, string[]> = {}
      for (const { uri, range: { start, end } } of found) {
        const file = uri.slice(ws.length)
        by[file] = [...(by[file] ?? []), `${start.line + 1}:${start.character + 1}`]
        expect(texts[file].split('\n')[start.line].slice(start.character, end.character)).toMatch(/^(add|Box|limit|plus2)$/)
      }
      return by
    }
    const renamed = async (name: string, find: string, newName: string) => {
      const edit = (await ask(name, find, 'onRenameRequest', { newName })) as WorkspaceEdit
      return Object.fromEntries(Object.keys(edit.changes ?? {}).map((uri) => [uri.slice(ws.length), applied(texts[uri.slice(ws.length)], edit, uri)]))
    }
    return { s, references, renamed }
  }

  const ADD = {
    'lib.ents': ['1:13', '4:30'],
    'one.ents': ['2:14', '6:32', '6:48'],
    'sub/two.ents': ['1:29', '2:20'],
    'three.ents': ['1:28', '2:28'],
    'six.ents': ['2:14', '5:36'],
    'five.ents': ['1:28', '3:30', '4:10'],
  }

  test('its references are those of every file that has it, asked from any', async () => {
    const { references } = await open('lib.ents', 'one.ents')
    expect(await references('lib.ents', 'add(')).toEqual(ADD)
    expect(await references('lib.ents', 'add(a, a)')).toEqual(ADD)
    for (const at of ['add"', 'add(a:', 'add(b', 'add(1)']) expect(await references('one.ents', at)).toEqual(ADD)
    // Without the declaration: an import is a use of it
    expect(await references('one.ents', 'add(b', false)).toEqual({ ...ADD, 'lib.ents': ['4:30'] })
  })

  test('of a generic type and a global, and of a file that is not open', async () => {
    const { references } = await open('one.ents')
    expect(await references('one.ents', 'Box(u32)')).toEqual({ 'lib.ents': ['2:13'], 'one.ents': ['3:14', '6:12'], 'six.ents': ['3:14', '5:12'] })
    expect(await references('one.ents', 'limit)')).toEqual({ 'lib.ents': ['3:15'], 'one.ents': ['4:18', '6:41'] })
  })

  test('renamed where it is declared, it is renamed where an import gives it the same name', async () => {
    const { renamed } = await open('lib.ents', 'three.ents')
    const all = await renamed('lib.ents', 'add(', 'total')
    expect(Object.keys(all).sort()).toEqual(['five.ents', 'lib.ents', 'one.ents', 'six.ents', 'three.ents'])
    expect(all['six.ents']).toContain('=> b.v.total(2)')
    expect(all['lib.ents']).toContain('export "add" func total(a: u32, b: u32) -> u32 => a + b')
    expect(all['lib.ents']).toContain('func twice(a: u32) -> u32 => total(a, a)')
    expect(all['one.ents']).toContain('"add" func total(a: u32, b: u32) -> u32')
    expect(all['one.ents']).toContain('=> total(b.v, limit).total(1)')
    expect(all['five.ents']).toContain('  import "./lib" ("add" func total(a: u32, b: u32) -> u32)\n  assert total(1, 2) == 3')
    expect((await renamed('lib.ents', 'Box(', 'Crate'))['one.ents']).toContain('"Box" func Crate(comptime T: type) -> type')
    expect((await renamed('lib.ents', 'limit', 'most'))['one.ents']).toContain('"limit" global most: u32')
  })

  test('an importer where the new name is taken keeps the old one, and that is said', async () => {
    const { s, renamed } = await open('lib.ents')
    const all = await renamed('lib.ents', 'add(', 'sum')
    expect(Object.keys(all).sort()).toEqual(['five.ents', 'lib.ents', 'one.ents', 'six.ents'])
    expect(s.notified).toEqual([{ type: 3, message: "'add' keeps its name in three.ents, where it could not be renamed to 'sum'" }])
  })

  // As in the call hierarchy: the client's addresses are not written as the
  // server's are
  for (const open of [['lib.ents'], ['one.ents', 'lib.ents', 'three.ents']]) {
    test(`with a client that writes its addresses its own way, with ${open.join(', ')} open`, async () => {
      const root = `${uriOf(pathOf('file:///w(x)') as string)}/`
      const asClient = (uri: string) => uri.replace(/\(/g, '%28').replace(/\)/g, '%29').replace(/(?<=\/[a-z]):/, '%3A')
      const at = new Map(Object.entries(texts).map(([name, text]) => [pathOf(`${root}${name}`) as string, text]))
      const s = server({ readFile: async (path) => at.get(path) ?? null, findFiles: async () => Object.keys(texts).map((name) => asClient(`${root}${name}`)) })
      for (const name of open) await s.open(asClient(`${root}${name}`), texts[name])
      const places = async (name: string, find: string) => {
        const found = await s.at<Promise<{ uri: string }[]>>('onReferences', asClient(`${root}${name}`), texts[name], texts[name].indexOf(find), { context: { includeDeclaration: true } })
        const by: Record<string, number> = {}
        for (const { uri } of found) by[asClient(uri).slice(asClient(root).length)] = (by[asClient(uri).slice(asClient(root).length)] ?? 0) + 1
        return by
      }
      const all = Object.fromEntries(Object.entries(ADD).map(([name, list]) => [name, list.length]))
      for (const name of open) expect(await places(name, 'add(')).toEqual(all)
      const edit = await s.at<Promise<WorkspaceEdit>>('onRenameRequest', asClient(`${root}lib.ents`), texts['lib.ents'], texts['lib.ents'].indexOf('add('), { newName: 'total' })
      expect(Object.keys(edit.changes ?? {}).map((uri) => asClient(uri).slice(asClient(root).length)).sort()).toEqual(['five.ents', 'lib.ents', 'one.ents', 'six.ents', 'three.ents'])
    })
  }

  test('renamed in a file that imports it, its name is that file\'s own', async () => {
    const { renamed } = await open('one.ents')
    expect(Object.keys(await renamed('one.ents', 'add(b', 'total'))).toEqual(['one.ents'])
  })
})

describe('workspace symbols', () => {
  test('the declarations of the files the editor finds and of the open documents', async () => {
    const files = new Map([
      [pathOf('file:///ws/a.ents') as string, 'export func alpha() -> u32 => 1\ntype Point = (x: i32, y: i32)\nimport "./b" ("beta" func beta())\n'],
      [pathOf('file:///ws/b.ents') as string, 'export func beta() {}\n'],
    ])
    const s = server({ findFiles: async () => ['file:///ws/a.ents', 'file:///ws/b.ents'], readFile: async (path) => files.get(path) ?? null })
    await s.open('file:///ws/c.ents', 'func gamma() {}\n')
    type Found = { name: string; location: { uri: string; range: { start: { line: number; character: number } } }; containerName?: string }
    const shown = (found: Found[]) => found.map((f) => `${f.name}${f.containerName ? ` in ${f.containerName}` : ''} ${f.location.uri.slice(-6)}:${f.location.range.start.line}:${f.location.range.start.character}`)
    // An import is not a declaration of the file that imports it.
    expect(shown(await s.ask<Promise<Found[]>>('onWorkspaceSymbol', { query: '' }))).toEqual([
      'gamma c.ents:0:5',
      'alpha a.ents:0:12',
      'Point a.ents:1:5',
      'x in Point a.ents:1:14',
      'y in Point a.ents:1:22',
      'beta b.ents:0:12',
    ])
    // The letters of the query, in order
    expect(shown(await s.ask<Promise<Found[]>>('onWorkspaceSymbol', { query: 'pt' }))).toEqual(['Point a.ents:1:5'])
  })
})

describe("a web editor's documents", () => {
  test('are named by the paths of their URIs, and the files beside them by theirs', () => {
    const main = 'vscode-vfs://github/creationix/encantis/examples/modular/main.ents'
    expect(pathFor(main, posix)).toBe('/creationix/encantis/examples/modular/main.ents')
    expect(uriFor('/creationix/encantis/examples/modular/util.ents', main, posix)).toBe('vscode-vfs://github/creationix/encantis/examples/modular/util.ents')
    expect(uriFor('/a/my file.ents', main, posix)).toBe('vscode-vfs://github/a/my%20file.ents')
    // On Windows the loader resolves a path with a drive and backslashes: the
    // URI made from it again is the document's.
    expect(uriFor('D:\\creationix\\encantis\\examples\\modular\\main.ents', main, win32)).toBe(main)
    const resolved = pathFor(main, win32) as string
    expect(uriFor(resolved, main, win32)).toBe(main)
    expect(pathFor('untitled:Untitled-1')).toBeNull()
    expect(pathFor('file:///project/a.ents')).toBe(pathOf('file:///project/a.ents'))
  })

  test('import files the server reads through the editor', async () => {
    const main = 'vscode-vfs://github/o/r/main.ents'
    const asked: string[] = []
    const s = server({
      readUri: async (uri) => {
        asked.push(uri)
        return uri.endsWith('/util.ents') ? 'export func add(a: i32, b: i32) -> i32 => a + b\n' : null
      },
    })
    const text = 'import "./util" (\n  "add" func add(a: i32, b: i32) -> i32\n  "mul" func mul(a: i32, b: i32) -> i32\n)\nexport func f(a: i32) -> i32 => mul(add(a, a), a)\n'
    await s.open(main, text)
    for (let i = 0; i < 100 && !s.sent.get(main)?.length; i++) await Bun.sleep(5)
    expect(asked).toEqual(['vscode-vfs://github/o/r/util.ents'])
    expect(s.sent.get(main)?.map((d) => d.message)).toContain("'mul' is not exported from './util'")
  })
})

describe('the program as it is', () => {
  const hovered = async (s: ReturnType<typeof server>, file: string, text: string, offset: number) =>
    (await s.at<Promise<{ contents: { value: string } } | null>>('onHover', file, text, offset))?.contents.value ?? null

  // A request sent while a document's first check runs waits for it (#308)
  test('a request during the first check of a file waits for it', async () => {
    const main = 'file:///ws/main.ents'
    const text = 'import "./lib" "dbl" func dbl(x: u32) -> u32\nexport func f(n: u32) -> u32 => dbl(n)\n'
    const s = server({ readFile: async (path) => (await Bun.sleep(50), path.endsWith('lib.ents') ? 'export func dbl(x: u32) -> u32 => x * 2\n' : null) })
    s.ask('onDidOpenTextDocument', { textDocument: { uri: main, languageId: 'encantis', version: 1, text } })
    expect(await hovered(s, main, text, text.indexOf('n: u32'))).toBe('```encantis\ninput n: u32\n```')
    expect(await s.ask<Promise<unknown[]>>('onDocumentSymbol', { textDocument: { uri: main } })).toHaveLength(2)
  })

  // An open file reached through a link to the workspace's folder is listed
  // once (#309)
  test('workspace symbols of a file open by another path are listed once', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-ws-'))
    try {
      await mkdir(join(dir, 'real'))
      await writeFile(join(dir, 'real', 'a.ents'), 'export func win_ceiling() -> u32 => 1\n')
      await symlink(join(dir, 'real'), join(dir, 'link'))
      const s = server({ findFiles: async () => [uriOf(join(dir, 'link', 'a.ents'))], readFile: async () => null })
      await s.open(uriOf(join(dir, 'real', 'a.ents')), 'export func win_ceiling() -> u32 => 1\n')
      const found = await s.ask<Promise<{ name: string }[]>>('onWorkspaceSymbol', { query: 'win' })
      expect(found.map((f) => f.name)).toEqual(['win_ceiling'])
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // A file that is not open is read again when it changes on disk (#313)
  test('a file changed outside the client is read again', async () => {
    const main = 'file:///ws/main.ents'
    const lib = 'file:///ws/lib.ents'
    const files = new Map([[pathOf(lib) as string, 'export func dbl(x: u32) -> u32 => x * 2\n']])
    const s = server({ readFile: async (path) => files.get(path) ?? null })
    s.ask('onInitialize', { capabilities: { workspace: { didChangeWatchedFiles: { dynamicRegistration: true } } } })
    s.ask('onInitialized', {})
    expect(s.registered).toEqual([['workspace/didChangeWatchedFiles', { watchers: [{ globPattern: '**/*.ents' }] }]])
    const text = 'import "./lib" "dbl" func dbl(x: u32) -> u32\nexport func f(n: u32) -> u32 => dbl(n)\n'
    await s.open(main, text)
    expect(s.sent.get(main)).toEqual([])
    files.set(pathOf(lib) as string, 'export func dbl(x: u64) -> u64 => x * 2\n')
    s.sent.delete(main)
    s.ask('onDidChangeWatchedFiles', { changes: [{ uri: lib, type: 2 }] })
    for (let i = 0; i < 200 && !s.sent.has(main); i++) await Bun.sleep(5)
    expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
  })

  // A dependency that stops parsing, and is then repaired, is still the
  // program's: its change is seen (#313)
  test('a dependency that did not load is read again when it changes', async () => {
    const main = 'file:///ws/main.ents'
    const lib = 'file:///ws/lib.ents'
    const files = new Map([[pathOf(lib) as string, 'export func dbl(x: u32) -> u32 => x * 2\n']])
    const s = server({ readFile: async (path) => files.get(path) ?? null })
    const text = 'import "./lib" "dbl" func dbl(x: u32) -> u32\nexport func f(n: u32) -> u32 => dbl(n)\n'
    await s.open(main, text)
    const changed = async (source: string) => {
      files.set(pathOf(lib) as string, source)
      s.sent.delete(main)
      s.ask('onDidChangeWatchedFiles', { changes: [{ uri: lib, type: 2 }] })
      for (let i = 0; i < 200 && !s.sent.has(main); i++) await Bun.sleep(5)
      return s.sent.has(main)
    }
    expect(await changed('export func dbl(x: u32 -> u32 => x * 2\n')).toBe(true)
    expect(await changed('export func dbl(x: u64) -> u64 => x * 2\n')).toBe(true)
    expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
  })

  // A file the program imports through a link, changed where it is saved
  // (#313)
  test('a change to a file imported through a link is seen', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-watch-'))
    try {
      await writeFile(join(dir, 'lib.ents'), 'export func dbl(x: u32) -> u32 => x * 2\n')
      await symlink('lib.ents', join(dir, 'link.ents'))
      const s = server({ readFile: (path) => readFile(path, 'utf8').catch(() => null) })
      const main = uriOf(join(dir, 'main.ents'))
      await s.open(main, 'import "./link" "dbl" func dbl(x: u32) -> u32\nexport func f(n: u32) -> u32 => dbl(n)\n')
      expect(s.sent.get(main)).toEqual([])
      await writeFile(join(dir, 'lib.ents'), 'export func dbl(x: u64) -> u64 => x * 2\n')
      s.sent.delete(main)
      s.ask('onDidChangeWatchedFiles', { changes: [{ uri: uriOf(join(dir, 'lib.ents')), type: 2 }] })
      for (let i = 0; i < 200 && !s.sent.has(main); i++) await Bun.sleep(5)
      expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  test('hover shows a result at its declaration and its assignment', async () => {
    const text = 'func f() -> (total: u32) { total = 42 }'
    const s = server()
    await s.open(uri, text)
    for (const at of [text.indexOf('total'), text.lastIndexOf('total')]) {
      expect(await hovered(s, uri, text, at)).toContain('total: u32')
    }
  })

  test('a parameter and a result field hover with their own types', async () => {
    const uri = 'file:///ws/io.ents'
    const text = 'type Feet = u32\ntype Meters = u32\nexport func f(x: Feet) -> (x: Meters) => x\n'
    const s = server()
    await s.open(uri, text)
    expect(await hovered(s, uri, text, text.indexOf('x: Feet'))).toContain('x: Feet')
    expect(await hovered(s, uri, text, text.indexOf('x: Meters'))).toContain('x: Meters')
  })

  // Two checks of one text, the second started as a file it reads changed:
  // the first, finishing last, does not publish over the second
  test('a check superseded by a later one of the same text publishes nothing', async () => {
    const main = 'file:///ws/main.ents'
    const lib = pathOf('file:///ws/lib.ents') as string
    let source = 'export func dbl(x: u32) -> u32 => x * 2\n'
    let reads = 0
    const s = server({
      readFile: async (path) => {
        if (path !== lib) return null
        const now = source
        if (reads++ === 0) await Bun.sleep(150)
        return now
      },
    })
    const text = 'import "./lib" "dbl" func dbl(x: u32) -> u32\nexport func f(n: u32) -> u32 => dbl(n)\n'
    s.ask('onDidOpenTextDocument', { textDocument: { uri: main, languageId: 'encantis', version: 1, text } })
    await Bun.sleep(10)
    source = 'export func dbl(x: u64) -> u64 => x * 2\n'
    s.ask('onDidChangeWatchedFiles', { changes: [{ uri: 'file:///ws/lib.ents', type: 2 }] })
    for (let i = 0; i < 200 && !s.sent.get(main)?.length; i++) await Bun.sleep(5)
    expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
    await Bun.sleep(250)
    expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
    expect(await hovered(s, main, text, text.indexOf('n: u32'))).toBe('```encantis\ninput n: u32\n```')
  })

  // An open document is what a program that imports it through a link reads,
  // not the file as it is saved
  test('a file imported through a link is read as it is open', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-open-'))
    try {
      await writeFile(join(dir, 'lib.ents'), 'export func dbl(x: u32) -> u32 => x * 2\nexport func one() -> u32 => 1\n')
      await symlink('lib.ents', join(dir, 'link.ents'))
      const s = server({ readFile: (path) => readFile(path, 'utf8').catch(() => null) })
      await s.open(uriOf(join(dir, 'lib.ents')), 'export func dbl(x: u64) -> u64 => x * 2\nexport func one() -> u32 => 1\n')
      const main = uriOf(join(dir, 'main.ents'))
      // The link read first, and the file it links to after it: both are
      // the open document
      await s.open(main, 'import "./link" "dbl" func dbl(x: u32) -> u32\nimport "./lib" "one" func one() -> u32\nexport func f(n: u32) -> u32 => dbl(n) + one()\n')
      expect(s.sent.get(main)?.map((d) => d.message).join('\n')).toContain('dbl')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // A module that reads this one through a link, before it reads it by its
  // own path, uses it all the same: a field it needs is not renamed
  test('a field a module reading the file through a link needs is not renamed', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-rename-'))
    try {
      const libText = 'export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\nexport func one() -> u32 => 1\n'
      const mainText = 'import "./link" "pair" func pair(n: u32) -> (count: u32, clipped: bool)\nimport "./lib" "one" func one() -> u32\nexport func f() -> u32 => pair(3).count + one()\n'
      await writeFile(join(dir, 'lib.ents'), libText)
      await writeFile(join(dir, 'main.ents'), mainText)
      await symlink('lib.ents', join(dir, 'link.ents'))
      const lib = uriOf(join(dir, 'lib.ents'))
      const main = uriOf(join(dir, 'main.ents'))
      const s = server({ findFiles: async () => [lib, main], readFile: (path) => readFile(path, 'utf8').catch(() => null) })
      await s.open(lib, libText)
      const rename = (offset: number, newName: string) => s.at<Promise<WorkspaceEdit>>('onRenameRequest', lib, libText, offset, { newName })
      expect(applied(mainText, await rename(libText.indexOf('count:'), 'total'), main)).toContain('func pair(n: u32) -> (total: u32, clipped: bool)\nimport "./lib" "one" func one() -> u32\nexport func f() -> u32 => pair(3).total + one()')
      expect(applied(libText, await rename(libText.indexOf('clipped:'), 'cut'), lib)).toContain('(count: u32, cut: bool)')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // A comment in a written type is left out of it, and a field named like a
  // builtin is the field
  test('a written type without its comments, and a field named like a builtin', async () => {
    const uri = 'file:///ws/c.ents'
    const text = 'type Pt = (q: i32, r: i32)\ntype S = (max: (i32) -> bool, at: (a: i32, // coordinate\n  b: Pt))\nexport func f(s: S, p: (a: i32, // coordinate\n  b: Pt)) -> i32 => p.a\n'
    const s = server()
    await s.open(uri, text)
    expect(await hovered(s, uri, text, text.indexOf('max:'))).toBe('```encantis\nmax: (i32) -> bool\n```')
    expect(await hovered(s, uri, text, text.indexOf('at:'))).toBe('```encantis\nat: (a: i32, b: Pt)\n```')
    expect(await hovered(s, uri, text, text.indexOf('p: ('))).toBe('```encantis\ninput p: (a: i32, b: Pt)\n```')
  })

  // A type is shown by the name it is written with (#310), and a banner is
  // no doc comment (#311)
  test('hover shows a type by its name, and a section banner is not a doc', async () => {
    const uri = 'file:///ws/v.ents'
    const text = `// --- The canonical types ---
type Pt = (q: i32, r: i32)
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)

// A board
type Board = (a: i32, b: Pt)
export func f(cells: *mut Vec(Pt), b: *Board) -> u32 {
  let c = cells
  return c.len + b.a as u32
}
`
    const s = server()
    await s.open(uri, text)
    expect(await hovered(s, uri, text, text.indexOf('cells:'))).toBe('```encantis\ninput cells: *mut Vec(Pt)\n```')
    expect(await hovered(s, uri, text, text.indexOf('c = cells'))).toBe('```encantis\nlet c: *mut Vec(Pt)\n```')
    expect(await hovered(s, uri, text, text.indexOf('cells\n'))).toBe('```encantis\ninput cells: *mut Vec(Pt)\n```')
    expect(await hovered(s, uri, text, text.indexOf('Pt ='))).toBe('```encantis\ntype Pt = (q: i32, r: i32)\n```')
    expect(await hovered(s, uri, text, text.indexOf('Board ='))).toBe('```encantis\ntype Board = (a: i32, b: Pt)\n```\n\nA board')
    expect(await hovered(s, uri, text, text.indexOf('b.a') + 2)).toBe('```encantis\nb.a: i32\n```')
    expect(await hovered(s, uri, text, text.indexOf('b: Pt'))).toBe('```encantis\nb: Pt\n```')
  })

  // Go to definition on a field and on an import's path (#312)
  test('go to definition on a field and on an import path', async () => {
    const main = 'file:///ws/main.ents'
    const lib = 'file:///ws/lib.ents'
    const libText = 'export func Box(comptime T: type) -> type => (q: T, r: T)\n'
    const s = server({ readFile: async (path) => (path === pathOf(lib) ? libText : null) })
    const text = 'import "./lib" "Box" func Box(comptime T: type) -> type\ntype Local = (x: i32)\nexport func f(p: Box(i32), l: Local) -> i32 => p.q + l.x\n'
    await s.open(main, text)
    type Place = { uri: string; range: { start: { line: number; character: number } } }
    const at = (place: Place | null) => place && `${place.uri.slice(-9)}:${place.range.start.line}:${place.range.start.character}`
    expect(at(await s.at<Promise<Place>>('onDefinition', main, text, text.indexOf('l.x') + 2))).toBe('main.ents:1:14')
    expect(at(await s.at<Promise<Place>>('onDefinition', main, text, text.indexOf('p.q') + 2))).toBe(`/lib.ents:0:${libText.indexOf('q:')}`)
    expect(at(await s.at<Promise<Place>>('onDefinition', main, text, text.indexOf('./lib') + 3))).toBe('/lib.ents:0:0')
  })
})

describe('quick fixes', () => {
  const file = 'file:///project/wide.ents'
  const text = 'export func area(w: i32, h: i32) -> i64 => w * h\nexport func sum(a: i64, b: i64) -> i64 => a + b\n'
  const actions = (s: ReturnType<typeof server>, offset: number, of = text) => {
    const at = s.at<{ range: unknown }>('onCodeAction', file, of, offset, {
      range: { start: { line: 0, character: offset }, end: { line: 0, character: offset } },
      context: { diagnostics: s.sent.get(file) ?? [] },
    })
    return at as unknown as CodeAction[]
  }

  test('a warning that says what to write offers it', async () => {
    const s = server()
    await s.open(file, text)
    expect(s.ask<{ capabilities: { codeActionProvider: unknown } }>('onInitialize', { capabilities: {} }).capabilities.codeActionProvider).toEqual({ codeActionKinds: ['quickfix'] })
    const found = actions(s, text.indexOf('* h'))
    expect(found.map((a) => [a.title, a.kind, a.isPreferred, a.diagnostics?.length])).toEqual([
      ['Widen to i64 first', 'quickfix', true, 1],
      ['Keep the wrap, as i32', 'quickfix', undefined, 1],
    ])
    expect(found.map((a) => applied(text, a.edit as WorkspaceEdit, file).split('\n')[0])).toEqual([
      'export func area(w: i32, h: i32) -> i64 => (w as i64) * h',
      'export func area(w: i32, h: i32) -> i64 => (w * h) as i32',
    ])
    // Nothing is offered elsewhere, nor once it is done
    expect(actions(s, text.indexOf('area'))).toEqual([])
    const fixed = applied(text, found[0].edit as WorkspaceEdit, file)
    await s.change(file, fixed)
    expect(actions(s, fixed.indexOf('* h'), fixed)).toEqual([])
  })

  test('a client that is told versions gets the edit at one', async () => {
    const s = server()
    s.ask('onInitialize', { capabilities: { workspace: { workspaceEdit: { documentChanges: true } } } })
    await s.open(file, text)
    const [first] = actions(s, text.indexOf('* h'))
    expect(first.edit?.changes).toBeUndefined()
    expect(first.edit?.documentChanges).toHaveLength(1)
  })
})
