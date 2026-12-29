// The language server's hover, driven through a connection that only keeps
// the handlers the server registers.

import { describe, expect, test } from 'bun:test'
import type { Connection, Hover, Location, MarkupContent } from 'vscode-languageserver/lib/common/api'
import { posix, win32 } from 'node:path'
import { pathOf, uriOf } from './paths'
import { startServer } from './serve'

type Handler = (params: unknown) => unknown

// Opens `text` as a document and returns what hovering at an offset shows.
function hoverIn(text: string): (offset: number) => string | null {
  const handlers = new Map<string, Handler>()
  const connection = new Proxy({}, {
    get(_target, name: string) {
      if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: () => {} }, callHierarchy: { onPrepare: () => {}, onIncomingCalls: () => {}, onOutgoingCalls: () => {} } }
      if (name === 'sendDiagnostics' || name === 'listen') return () => {}
      return (handler: Handler) => {
        handlers.set(name, handler)
        return { dispose() {} }
      }
    },
  }) as Connection
  startServer(connection)
  const uri = 'file:///hover.ents'
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
  return (offset) => {
    const before = text.slice(0, offset)
    const position = { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
    const hover = handlers.get('onHover')?.({ textDocument: { uri }, position }) as Hover | null
    return hover ? (hover.contents as MarkupContent).value : null
  }
}

describe('hover', () => {
  test('a literal in single quotes shows its codepoint', () => {
    const source = "export func f(c: u8) -> bool => c == 'a' || c == '\\n'\n"
    const hover = hoverIn(source)
    expect(hover(source.indexOf("'a'"))).toContain("'a':u8 = 97")
    expect(hover(source.indexOf("'a'") + 1)).toContain("'a':u8 = 97")
    expect(hover(source.indexOf("'\\n'") + 2)).toContain("'\\n':u8 = 10")
  })

  test('a variable is shown with its type as written, and with its solved type where none is', () => {
    const source = 'type Index = u32\nglobal g: Index = 0\nexport func f(x: u32) -> u32 {\n  let a: Index = x\n  let b = a\n  let c = x\n  return a + b + c + g\n}\n'
    const hover = hoverIn(source)
    expect(hover(source.indexOf('a: Index'))).toContain('let a: Index')
    expect(hover(source.indexOf('a + b'))).toContain('let a: Index')
    expect(hover(source.indexOf('g: Index'))).toContain('global g: Index')
    expect(hover(source.indexOf('+ g') + 2)).toContain('global g: Index')
    expect(hover(source.indexOf('c = x'))).toContain('let c: u32')
  })

  test('an inline function says so where it is declared and where it is called', () => {
    const source = 'inline func sq(x: i32) -> i32 => x * x\nexport func f(a: i32) -> i32 => sq(a)\n'
    const hover = hoverIn(source)
    expect(hover(source.indexOf('sq'))).toContain('inline func sq(x: i32) -> i32')
    expect(hover(source.indexOf('sq(a)'))).toContain('inline func sq(x: i32) -> i32')
    expect(hover(source.indexOf('f('))).not.toContain('inline')
  })

  test('a name of the module is shown where it is declared and where it is used', () => {
    const source = 'global x: u32 = 0\nexport func f(n: u32) -> u32 => n + x\n'
    const hover = hoverIn(source)
    expect(hover(source.indexOf('x:'))).toContain('global x: u32')
    expect(hover(source.indexOf('+ x') + 2)).toContain('global x: u32')
    expect(hover(source.indexOf('n +'))).toContain('n: u32')
  })

  // A generic's own names are shown with the type they are declared with and,
  // below it, their type in each instance; while nothing has called it, only
  // where a type is written. By name alone, one of its own names was shown as
  // whatever else is spelled the same.
  const generic = `global x: u32 = 0
func id(comptime T: type, x: T, max: T) -> T {
  let sqrt = x
  return if sqrt > max { sqrt } else { twice(x) }
}
func twice(n: u32) -> u32 => n * 2
`
  for (const [what, source] of [
    ['never instantiated', generic],
    ['instantiated', `${generic}export func f(n: u32) -> u32 => id(n, 9) + x\n`],
  ]) {
    test(`a generic's own names are not the module's or a builtin's (${what})`, () => {
      const hover = hoverIn(source)
      const at = (text: string) => source.indexOf(text, source.indexOf('func id'))
      const instance = '\n\n- in `id(T = u32)`: `u32`'
      // Declared with its type written: shown so with no instance too.
      const declared = (offset: number, shown: string) => {
        expect(hover(offset)).toBe(`\`\`\`encantis\n${shown}\n\`\`\`${what === 'instantiated' ? instance : ''}`)
      }
      // Used, or declared without a type: known only from an instance.
      const own = (offset: number, shown: string) => {
        if (what === 'instantiated') expect(hover(offset)).toBe(`\`\`\`encantis\n${shown}\n\`\`\`${instance}`)
        else expect(hover(offset)).toBeNull()
      }
      // The parameter x and its uses: not the global x.
      declared(at('x: T'), 'input x: T')
      own(at('= x') + 2, 'input x: T')
      own(at('twice(x)') + 6, 'input x: T')
      // A parameter and a local named like builtins.
      declared(at('max: T'), 'input max: T')
      own(at('> max') + 2, 'input max: T')
      own(at('sqrt = x'), 'let sqrt: u32')
      // The type parameter, where it is declared and where it is used.
      declared(at('T: type'), 'comptime T: type')
      declared(at('x: T') + 3, 'comptime T: type')
      // What the body names in the module is still found, and so is the
      // global outside the generic.
      expect(hover(at('twice(x)'))).toContain('twice')
      expect(hover(source.indexOf('x: u32'))).toContain('global x: u32')
    })
  }

  test('a generic type\'s own names are not the module\'s or a builtin\'s', () => {
    // Its type parameter and its fields, as declared and in each
    // application: by name, the fields were shown as the builtins min and
    // max and as the global len.
    const source = `global len: u32 = 7
func Range(comptime T: type) -> type => (min: T, max: T, len: u32)
export func f(r: Range(u8)) -> u32 => r.len + len
`
    const hover = hoverIn(source)
    const at = (text: string) => source.indexOf(text, source.indexOf('func Range'))
    const shown = (text: string, details: string) => `\`\`\`encantis\n${text}\n\`\`\`\n\n- in \`Range(u8)\`: \`${details}\``
    expect(hover(at('T: type'))).toBe(shown('comptime T: type', 'u8'))
    expect(hover(at('min: T') + 5)).toBe(shown('comptime T: type', 'u8'))
    expect(hover(at('min: T'))).toBe(shown('min: T', 'u8'))
    expect(hover(at('max: T'))).toBe(shown('max: T', 'u8'))
    expect(hover(at('len: u32'))).toBe(shown('len: u32', 'u32'))
    // The generic type is shown by its name with its applications, where it
    // is declared and where it is applied, and the global outside it.
    const range = shown('type Range = (comptime T: type) -> type => (min: T, max: T, len: u32)', '(min: u8, max: u8, len: u32)')
    expect(hover(at('Range(comptime'))).toBe(range)
    expect(hover(at('Range(u8)'))).toBe(range)
    expect(hover(source.indexOf('+ len') + 2)).toContain('global len: u32')
  })

  test('a type parameter of a generic type is not a type of the module with its name', () => {
    const source = 'type T = u64\nfunc Box(comptime T: type) -> type => (v: T)\n'
    const hover = hoverIn(source)
    expect(hover(source.indexOf('T: type'))).toBe('```encantis\ncomptime T: type\n```')
    expect(hover(source.indexOf('v: T') + 3)).toBe('```encantis\ncomptime T: type\n```')
    expect(hover(source.indexOf('T = u64'))).toContain('u64')
  })

  test('a type parameter is not a type of the module with its name', () => {
    // The checker reports the clash; the editor still must not answer for the wrong T.
    const source = 'type T = u64\nfunc id(comptime T: type, x: T) -> T => x\n'
    const hover = hoverIn(source)
    expect(hover(source.indexOf('T: type'))).toBe('```encantis\ncomptime T: type\n```')
    expect(hover(source.indexOf('x: T') + 3)).toBe('```encantis\ncomptime T: type\n```')
    expect(hover(source.indexOf('T = u64'))).toContain('u64')
  })

  // Each name is what it is where it stands. By name, a field of a type was
  // shown as the global it is spelled like, the binding of an if let had no
  // hover, the index of a for was shown as its value, and a global's own
  // declaration as a parameter spelled like it.
  test('a field, a binding and a parameter named like a global are themselves', () => {
    const source = `global x: u32 = 7
type Pt = (x: i32, y: i32)
export func f(p: Pt, xs: []u32, o: ?*u32) -> u32 {
  let s = p.x as u32
  for i, v in xs {
    s += v * i
  }
  if let q = o {
    s += q.*
  }
  return s + x
}
export func g(x: u8) -> u8 => x
`
    const hover = hoverIn(source)
    // A field is shown with its type where it is declared, and as a field,
    // not the variable it is of, where it is used (#311)
    expect(hover(source.indexOf('x: i32'))).toBe('```encantis\nx: i32\n```')
    expect(hover(source.indexOf('y: i32'))).toBe('```encantis\ny: i32\n```')
    expect(hover(source.indexOf('p.x') + 2)).toBe('```encantis\np.x: i32\n```')
    expect(hover(source.indexOf('i, v'))).toContain('let i: u32')
    expect(hover(source.indexOf('v in'))).toContain('let v: u32')
    expect(hover(source.indexOf('q = o'))).toContain('let q: *u32')
    expect(hover(source.indexOf('x: u32'))).toContain('global x: u32')
    expect(hover(source.indexOf('+ x') + 2)).toContain('global x: u32')
    expect(hover(source.indexOf('x: u8'))).toContain('input x: u8')
  })
})

// The handlers the server registers for a document, called at an offset
function serverFor(text: string): (handler: string, offset: number, extra?: object) => unknown {
  const handlers = new Map<string, Handler>()
  const connection = new Proxy({}, {
    get(_target, name: string) {
      if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: () => {} }, callHierarchy: { onPrepare: () => {}, onIncomingCalls: () => {}, onOutgoingCalls: () => {} } }
      if (name === 'sendDiagnostics' || name === 'listen') return () => {}
      return (handler: Handler) => {
        handlers.set(name, handler)
        return { dispose() {} }
      }
    },
  }) as Connection
  startServer(connection)
  const uri = 'file:///hover.ents'
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
  return (handler, offset, extra = {}) => {
    const before = text.slice(0, offset)
    const position = { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
    return handlers.get(handler)?.({ textDocument: { uri }, position, ...extra })
  }
}

describe('generics in the editor', () => {
  const source = `func eq_u32(a: u32, b: u32) -> bool => a == b
func eq_f64(a: f64, b: f64) -> bool => a == b
func eq_i64(a: i64, b: i64) -> bool => a == b
func index_of(comptime T: type, xs: []T, x: T, comptime eq: (T, T) -> bool) -> u32 {
  for i, y in xs {
    return i when eq(y, x)
  }
  return xs.len
}
func twice(n: u32) -> u32 => n * 2
data us = [1:u32, 2, 3]
data fs = [1.0:f64, 2.0]
export func f() -> u32 => index_of(us, 2, eq_u32) + index_of(fs, 2.0, eq_f64) + (7:u32).twice()
`
  const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value

  test('hover in a generic\'s body lists what a name is and what a call calls in each instance', () => {
    const server = serverFor(source)
    expect(value(server('onHover', source.indexOf('x: T')))).toBe(
      '```encantis\ninput x: T\n```\n\n- in `index_of(T = u32, eq = eq_u32)`: `u32`\n- in `index_of(T = f64, eq = eq_f64)`: `f64`',
    )
    expect(value(server('onHover', source.indexOf('eq(y')))).toBe(
      '```encantis\ncomptime eq: (T, T) -> bool\n```\n\n- in `index_of(T = u32, eq = eq_u32)`: `eq_u32(a: u32, b: u32) -> bool`\n- in `index_of(T = f64, eq = eq_f64)`: `eq_f64(a: f64, b: f64) -> bool`',
    )
  })

  test('hover at a call says which instance it calls, and at a method the call it is', () => {
    const server = serverFor(source)
    expect(value(server('onHover', source.indexOf('index_of(fs')))).toBe(
      '```encantis\nfunc index_of(xs: []f64, x: f64) -> u32\n```\n\ncalls `index_of(T = f64, eq = eq_f64)`',
    )
    expect(value(server('onHover', source.indexOf('twice()')))).toBe(
      '```encantis\nfunc twice(n: u32) -> u32\n```\n\nthe call `twice((7:u32))`',
    )
  })

  test('definition and references follow what the checker recorded, per instance in a generic\'s body', () => {
    const server = serverFor(source)
    const place = (offset: number) => ({ line: source.slice(0, offset).split('\n').length - 1, character: offset - source.lastIndexOf('\n', offset - 1) - 1 })
    const call = source.indexOf('eq(y')
    const at = (location: unknown) => (location as { range: { start: { line: number; character: number } } }).range.start
    // The call in the body is of the comptime function parameter.
    expect(at(server('onDefinition', call))).toEqual(place(source.indexOf('eq: (T')))
    const refs = (text: string, includeDeclaration = false) =>
      (server('onReferences', source.indexOf(text), { context: { includeDeclaration } }) as unknown[]).map(at)
    expect(refs('eq(y')).toEqual([place(call)])
    // A function given for it is used where it is given.
    expect(refs('eq_u32(a')).toEqual([place(source.indexOf('eq_u32)'))])
    expect(refs('eq_f64(a')).toEqual([place(source.indexOf('eq_f64)'))])
    // Nothing gives eq_i64.
    expect(refs('eq_i64(a')).toEqual([])
    expect(refs('eq_i64(a', true)).toEqual([{ line: 2, character: 5 }])
  })

  test('a name with no hint is not a type parameter or a comptime parameter spelled like it', () => {
    // f in the slice has no hint, and was looked up by name: it was shown as
    // the comptime parameter f of twice.
    const program = `data space = mut [0:u8; 64]
func twice(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(f(x))
func inc(x: u32) -> u32 => x + 1
func sum(xs: []u32) -> u32 => xs.len
export func g() -> u32 => twice(inc, 1)
test "t" {
  let f = space as [*]mut u32
  f[0] = 1
  assert sum(f[0..1]) == 1
}
`
    const server = serverFor(program)
    const shown = server('onHover', program.indexOf('f[0..1]')) as Hover | null
    expect(shown === null || !value(shown).includes('comptime')).toBe(true)
    // Where they have hints, they are themselves.
    expect(value(server('onHover', program.indexOf('f: (T)')))).toStartWith('```encantis\ncomptime f: (T) -> T\n```')
    expect(value(server('onHover', program.indexOf('f(x)')))).toStartWith('```encantis\ncomptime f: (T) -> T\n```')
  })
})

// A document that imports other source files is checked as part of its
// program, read from the open documents and, where the server can, from
// disk. Where an import cannot be read the document is checked on its own.
describe('a document with source imports', () => {
  // third is given an array of two: an error of its instance, which only
  // the library's body can tell
  const LIB = 'export func bucket(comptime K: int, k: K, n: u32) -> u32 => hash(k to u32) % n\nfunc hash(k: u32) -> u32 => k * 0x45d9f3b\nexport func third(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]\n'
  const MAIN = 'import "./lib" "bucket" func bucket(comptime K: int, k: K, n: u32) -> u32\nexport func f(x: u16) -> u32 => bucket(x, 16)\nexport func g(x: u32) -> u32 => bucket(x, 16)\nimport "./lib" "third" func third(comptime n: u32, xs: *[n]u32) -> u32\ndata two = [1:u32, 2]\nexport func h() -> u32 => third(two)\n'
  const libUri = 'file:///project/lib.ents'
  const mainUri = 'file:///project/main.ents'

  type Sent = { uri: string; diagnostics: { message: string; relatedInformation?: { location: { uri: string } }[] }[] }

  // Opens the documents in order, with the reader given, and returns what
  // the server says of the last one.
  async function open(documents: [string, string][], readFile?: (path: string) => Promise<string | null>) {
    const handlers = new Map<string, Handler>()
    const sent: Sent[] = []
    const connection = new Proxy({}, {
      get(_target, name: string) {
        if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: () => {} }, callHierarchy: { onPrepare: () => {}, onIncomingCalls: () => {}, onOutgoingCalls: () => {} } }
        if (name === 'listen') return () => {}
        if (name === 'sendDiagnostics') return (params: Sent) => sent.push(params)
        return (handler: Handler) => {
          handlers.set(name, handler)
          return { dispose() {} }
        }
      },
    }) as Connection
    startServer(connection, { readFile })
    for (const [uri, text] of documents) {
      handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
    }
    const [uri, text] = documents[documents.length - 1]
    for (let i = 0; i < 100 && !sent.some((s) => s.uri === uri); i++) await Bun.sleep(5)
    // A place in the last document, as a request names it
    const at = (offset: number) => {
      const before = text.slice(0, offset)
      return { textDocument: { uri }, position: { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 } }
    }
    const hover = (offset: number) => {
      const shown = handlers.get('onHover')?.(at(offset)) as Hover | null
      return shown ? (shown.contents as MarkupContent).value : null
    }
    return { diagnostics: sent.filter((s) => s.uri === uri).at(-1)?.diagnostics ?? [], hover, at, handlers, sent }
  }

  const failed = 'third(n = 2) cannot be instantiated: index 2 out of bounds for *[2]u32 (lib.ents:3:62)'

  test('an import the server reads from disk', async () => {
    // Asked for by the path the loader names it by: on Windows with a drive.
    const files = new Map([[pathOf(libUri), LIB]])
    const { diagnostics, hover } = await open([[mainUri, MAIN]], async (path) => files.get(path) ?? null)
    expect(diagnostics.map((d) => d.message)).toEqual([failed])
    // The call shows the instance it calls, with its signature.
    expect(hover(MAIN.lastIndexOf('bucket('))).toBe('```encantis\nfunc bucket(k: u32, n: u32) -> u32\n```\n\ncalls `bucket(K = u32)`')
  })

  // One function imported again, by another spelling of its file's path, is
  // the first import's: one definition, with both imports among its places
  // (sixth review)
  test('a function imported twice is one name in the editor', async () => {
    const twice = 'import "./lib" "dbl" func dbl(x: u32) -> u32\nimport "./lib.ents" "dbl" func dbl(x: u32) -> u32\nexport func m() -> u32 => dbl(1)\n'
    const files = new Map([[pathOf(libUri), 'export func dbl(x: u32) -> u32 => x * 2\n']])
    const { diagnostics, at, handlers } = await open([[mainUri, twice]], async (path) => files.get(path) ?? null)
    expect(diagnostics).toEqual([])
    const refs = async (offset: number) =>
      ((await handlers.get('onReferences')?.({ ...at(offset), context: { includeDeclaration: true } })) as Location[]).filter((l) => l.uri === mainUri).map((l) => l.range.start.line)
    expect(await refs(twice.indexOf('dbl(x'))).toEqual([0, 1, 2])
    expect(await refs(twice.lastIndexOf('dbl(x'))).toEqual([0, 1, 2])
    expect((handlers.get('onDefinition')?.(at(twice.indexOf('dbl(1'))) as Location).range.start.line).toBe(0)
  })

  test('an import that is open, with no disk to read', async () => {
    const { diagnostics } = await open([[libUri, LIB], [mainUri, MAIN]])
    expect(diagnostics.map((d) => d.message)).toEqual([failed])
  })

  test('an imported generic is defined at its import, and used at its calls', async () => {
    const { at, handlers } = await open([[libUri, LIB], [mainUri, MAIN]])
    const call = MAIN.lastIndexOf('bucket(')
    const line = (location: Location) => `${location.range.start.line}:${location.range.start.character}`
    expect(line(handlers.get('onDefinition')?.(at(call)) as Location)).toBe('0:29')
    const references = (await handlers.get('onReferences')?.({ ...at(call), context: { includeDeclaration: false } })) as Location[]
    // (declared in the other file: the import is a use of it)
    expect(references.map(line)).toEqual(['0:29', '1:32', '2:32'])
  })

  // From the import, the next step: what the other file exports, from the
  // name it is exported by and from the name it is given here. A use still
  // goes to the import (above), and so does a host's import, which has no
  // file.
  test('an import is defined where the file it imports from exports it', async () => {
    const { at, handlers } = await open([[libUri, LIB], [mainUri, MAIN]])
    const definition = (offset: number) => handlers.get('onDefinition')?.(at(offset)) as Location | null
    const exported = { uri: libUri, range: { start: { line: 0, character: 12 }, end: { line: 0, character: 18 } } }
    expect(definition(MAIN.indexOf('"bucket"'))).toEqual(exported)
    expect(definition(MAIN.indexOf('"bucket"') + 3)).toEqual(exported)
    expect(definition(MAIN.indexOf('func bucket') + 7)).toEqual(exported)
    // A parameter of the signature the import writes is no step to the export.
    expect(definition(MAIN.indexOf('k: K'))).toBeNull()
  })

  test('an export read from disk, and a global', async () => {
    const lib = 'global unused: u32 = 0\nexport "limit" global max_items: u32 = 4\n'
    const main = 'import "./lib" "limit" global limit: u32\nexport func f() -> u32 => limit\n'
    const files = new Map([[pathOf(libUri), lib]])
    const { at, handlers } = await open([[mainUri, main]], async (path) => files.get(path) ?? null)
    const definition = handlers.get('onDefinition')?.(at(main.indexOf('limit:'))) as Location
    // The file's URI as made from its path: on Windows with its drive
    expect(definition).toEqual({ uri: uriOf(pathOf(libUri) as string), range: { start: { line: 1, character: 22 }, end: { line: 1, character: 31 } } })
  })

  test("an import's path is a link to its file", async () => {
    const source = `import "./lib" "bucket" func bucket(comptime K: int, k: K, n: u32) -> u32\nimport "env" "log" func log(x: u32)\nexport func g(x: u32) -> u32 => bucket(x, 16)\n`
    const { handlers } = await open([[libUri, LIB], [mainUri, source]])
    const links = handlers.get('onDocumentLinks')?.({ textDocument: { uri: mainUri } })
    expect(links).toEqual([{ range: { start: { line: 0, character: 8 }, end: { line: 0, character: 13 } }, target: libUri }])
  })

  test('a document is checked again when a file of its program changes', async () => {
    const { diagnostics, sent, handlers } = await open([[libUri, LIB], [mainUri, MAIN]])
    expect(diagnostics.map((d) => d.message)).toEqual([failed])
    const fixed = LIB.replace('xs[2]', 'xs[1]')
    handlers.get('onDidChangeTextDocument')?.({ textDocument: { uri: libUri, version: 2 }, contentChanges: [{ text: fixed }] })
    const latest = () => sent.filter((s) => s.uri === mainUri).at(-1)?.diagnostics
    for (let i = 0; i < 100 && latest()?.length !== 0; i++) await Bun.sleep(5)
    expect(latest()).toEqual([])
  })

  test('an import that cannot be read: the document is checked by the signatures its imports write', async () => {
    const { diagnostics } = await open([[mainUri, MAIN]])
    expect(diagnostics).toEqual([])
  })

  // An open document is found by the path of its file, not by a URI made
  // again from that path: VS Code encodes more of a path than encodeURI does
  // (here the parentheses; on Windows the colon of every drive, d%3A), and
  // the document was not found, nor was the document's own text read on
  // Windows.
  test('an open import is found by its path, however its URI is written', async () => {
    const dir = 'file:///project/my%20%28copy%29'
    const { diagnostics } = await open([[`${dir}/lib.ents`, LIB], [`${dir}/main.ents`, MAIN]])
    expect(diagnostics.map((d) => d.message)).toEqual([failed])
  })
})

// The path of a file a file: URI names, as the loader names it, and back:
// on Windows the path has its drive, with the letter in one case whichever
// a client writes, and backslashes. Emulated with path.win32 on any platform.
describe('file URIs and paths', () => {
  test('on Windows', () => {
    expect(pathOf('file:///d%3A/a/encantis/main.ents', win32)).toBe('d:\\a\\encantis\\main.ents')
    expect(pathOf('file:///D:/a/encantis/main.ents', win32)).toBe('d:\\a\\encantis\\main.ents')
    expect(pathOf('file:///c%3A/Users/me/my%20%28copy%29/lib.ents', win32)).toBe('c:\\Users\\me\\my (copy)\\lib.ents')
    expect(pathOf('file://server/share/lib.ents', win32)).toBe('\\\\server\\share\\lib.ents')
    for (const path of ['d:\\a\\encantis\\main.ents', 'c:\\my (copy)\\a#b?c 100%.ents', '\\\\server\\share\\lib.ents']) {
      expect(pathOf(uriOf(path, win32), win32)).toBe(path)
    }
    expect(uriOf('d:\\a\\b c\\lib.ents', win32)).toBe('file:///d:/a/b%20c/lib.ents')
  })

  test('elsewhere', () => {
    expect(pathOf('file:///project/my%20%28copy%29/main.ents', posix)).toBe('/project/my (copy)/main.ents')
    for (const path of ['/project/main.ents', '/my (copy)/a#b?c 100%.ents', '/a\\b.ents']) {
      expect(pathOf(uriOf(path, posix), posix)).toBe(path)
    }
    expect(uriOf('/a/b c/lib.ents', posix)).toBe('file:///a/b%20c/lib.ents')
  })

  test('a document that is no file has no path', () => {
    expect(pathOf('untitled:Untitled-1')).toBeNull()
    expect(pathOf('vscode-vfs://github/creationix/encantis/main.ents')).toBeNull()
  })
})

// A document opened in the server and then edited: each change replaces its
// text, as an editor sends it.
function editedServer(text: string) {
  const handlers = new Map<string, Handler>()
  const connection = new Proxy({}, {
    get(_target, name: string) {
      if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: () => {} }, callHierarchy: { onPrepare: () => {}, onIncomingCalls: () => {}, onOutgoingCalls: () => {} } }
      if (name === 'sendDiagnostics' || name === 'listen') return () => {}
      return (handler: Handler) => {
        handlers.set(name, handler)
        return { dispose() {} }
      }
    },
  }) as Connection
  startServer(connection)
  const uri = 'file:///edited.ents'
  let current = text
  let version = 1
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version, text } })
  return {
    change(next: string) {
      current = next
      version++
      handlers.get('onDidChangeTextDocument')?.({ textDocument: { uri, version }, contentChanges: [{ text: next }] })
    },
    at(handler: string, offset: number, extra: object = {}) {
      const before = current.slice(0, offset)
      const position = { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
      return handlers.get(handler)?.({ textDocument: { uri }, position, ...extra })
    },
  }
}

describe('queries of edited text', () => {
  const start = (location: unknown) => {
    const { line, character } = (location as Location).range.start
    return `${line}:${character}`
  }
  const shown = (hover: unknown) => (hover ? ((hover as Hover).contents as MarkupContent).value : null)

  // While the text does not parse, the last analysis was of older text: the
  // call of b was answered with a and a's uses, and hover described a (and a
  // renamed local by its old name). The queries answer from an analysis of
  // the text as it is now, with the line that does not parse left out.
  test('while a line does not parse, the rest is answered as it is now', () => {
    const before = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f(x: u32) -> u32 {\n  let y = x\n  return a() + y\n}\n'
    const server = editedServer(before)
    expect(start(server.at('onDefinition', before.lastIndexOf('a()')))).toBe('0:5')
    const broken = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f(x: u32) -> u32 {\n  let z = x\n  return b() + z\n}\nlet = \n'
    server.change(broken)
    const call = broken.lastIndexOf('b()')
    expect(shown(server.at('onHover', call))).toBe('```encantis\nfunc b() -> u32\n```')
    expect(start(server.at('onDefinition', call))).toBe('1:5')
    expect((server.at('onReferences', call, { context: { includeDeclaration: true } }) as unknown[]).map(start)).toEqual(['1:5', '4:9'])
    expect(shown(server.at('onHover', broken.lastIndexOf('z')))).toBe('```encantis\nlet z: u32\n```')
    // What does not parse is not answered for.
    expect(server.at('onHover', broken.indexOf('let ='))).toBeNull()
    // Once it parses, it is answered from its own analysis.
    const fixed = broken.replace('let = \n', '')
    server.change(fixed)
    expect(start(server.at('onDefinition', fixed.lastIndexOf('b()')))).toBe('1:5')
  })

  // What was left out can declare a name the rest uses: without it, the
  // analysis knows the name not at all and takes it for anything (here the
  // type P, so that q was shown as an i32), or takes it for another thing
  // (the other function h; a builtin, whose name a function there can
  // take). What it says of a declaration that names such a name, of one
  // that names what such a declaration declares (the global origin), of a
  // generic one of them calls (its instances are made by its calls), and of
  // what was left out itself is not shown.
  test('what can differ once what is left out is written again is not answered for', () => {
    const before = `type P = (x: i32, y: i32)
func h(x: u32) -> u32 => x
func id(comptime T: type, v: T) -> T => v
func two() -> u32 => 2
global origin: P = (x: 0, y: 0)
export func f() -> u32 {
  let r = h(two())
  return min(r, two())
}
export func g(q: P) -> i32 => id(q).x
export func d() -> i32 {
  let o = origin
  return 0
}
type Q = (p: P)
global gq: Q = (p: (x: 0, y: 0))
export func dq() -> u32 {
  let z = gq
  return 1
}
func gone() -> u64 => 1
export func e() -> u32 {
  let w = gone()
  return 1
}
func id2(comptime T: type, v: T) -> T => v
export func k(n: u32) -> u32 => id2(n)
export func s() -> []u8 => "abc"
`
    const server = editedServer(before)
    expect(shown(server.at('onHover', before.indexOf('q: P')))).toBe('```encantis\ninput q: P\n```')
    expect(shown(server.at('onHover', before.indexOf('=> v') + 3))).toContain('in `id(T = P)`')
    expect(shown(server.at('onHover', before.indexOf('"abc"')))).toContain('"abc":[]u8 = 0x')
    const broken = `${before.replace('y: i32)\n', 'y:\n').replace('func gone() -> u64 => 1', 'func gone() -> u64 =>')}func h(x: f64) -> []u8 {\n  let min = "min"\n  return h(id2(1.5)\n}\n`
    server.change(broken)
    const at = (text: string, skip = 0) => broken.indexOf(text) + skip
    for (const query of ['onHover', 'onDefinition']) {
      for (const offset of [at('h(two'), at('min(r'), at('h(x: u32)'), at('r = h'), at('q: P'), at('=> v', 3), at('o = origin'), at('z = gq'), at('w = gone'), broken.indexOf('=> v', at('func id2')) + 3, at('min = "'), at('h(id2')]) {
        expect(server.at(query, offset)).toBeNull()
      }
    }
    for (const offset of [at('h(x: u32)'), at('two()')]) {
      expect(server.at('onReferences', offset, { context: { includeDeclaration: true } })).toBeNull()
    }
    // What names none of it still is, but where data is laid out is not
    // known: what is left out can have data.
    expect(shown(server.at('onHover', at('k(n')))).toBe('```encantis\nfunc k(n: u32) -> u32\n```')
    expect(shown(server.at('onHover', at('(n)', 1)))).toBe('```encantis\ninput n: u32\n```')
    expect(shown(server.at('onHover', at('"abc"')))).toBe('```encantis\n"abc":[]u8\n```')
    expect(start(server.at('onDefinition', at('two()')))).toBe('3:5')
  })

  // A line that goes on with the declaration before it (the parser read on
  // into it) was left out alone, and that declaration was answered for as
  // the part before the line: def k as 1, where the text says 1 + 2 and more.
  test('a declaration that goes on into a line that does not parse is not answered for', () => {
    const before = 'def k = 1.0\n  + 2.5\nexport func f() -> f64 => k\nexport func g(x: u32) -> u32 => x\n'
    const server = editedServer(before)
    expect(shown(server.at('onHover', before.lastIndexOf('k')))).toBe('```encantis\ndef k: f64 = 3.5\n```')
    const broken = before.replace('2.5', '2.5 x')
    server.change(broken)
    expect(server.at('onHover', broken.lastIndexOf('k'))).toBeNull()
    expect(server.at('onDefinition', broken.lastIndexOf('k'))).toBeNull()
    expect(server.at('onHover', broken.indexOf('k'))).toBeNull()
    expect(shown(server.at('onHover', broken.lastIndexOf('x')))).toBe('```encantis\ninput x: u32\n```')
  })

  // Checked on its own (the web's editor reads no files), a module that
  // imports a generic type lists no errors: nothing says what depends on
  // what is left out, and nothing is answered for.
  test('a module whose errors are left to its program is not answered for while it does not parse', async () => {
    const before = 'import "./lib" "Vec" func Vec(comptime T: type) -> type\ntype P = (x: i32, y: i32)\nexport func g(q: P) -> i32 => q.x\n'
    const server = editedServer(before)
    // Its program is read first (here it cannot be): no file is read, and
    // what is waited for is done before a timer is.
    await Bun.sleep(0)
    expect(shown(server.at('onHover', before.indexOf('q: P')))).toBe('```encantis\ninput q: P\n```')
    const broken = before.replace('y: i32)\n', 'y:\n')
    server.change(broken)
    await Bun.sleep(0)
    expect(server.at('onHover', broken.indexOf('q: P'))).toBeNull()
  })

  // Where no part of the text can be left out for the rest to parse, there
  // is no analysis of it, and none of older text answers.
  test('with no analysis of the text as it is now, nothing is answered from an older one', () => {
    const before = 'func a() -> u32 => 1\nfunc b() -> u32 => 2\nexport func f() -> u32 => a()\n'
    const server = editedServer(before)
    expect(shown(server.at('onHover', before.lastIndexOf('a()')))).toBe('```encantis\nfunc a() -> u32\n```')
    const broken = `${before.replace('=> a()', '=> b()')}${'let =\nfunc c() -> u32 => 3\n'.repeat(10)}`
    server.change(broken)
    const call = broken.lastIndexOf('b()')
    expect(server.at('onHover', call)).toBeNull()
    expect(server.at('onDefinition', call)).toBeNull()
    // A primitive type is the same whatever the text says.
    expect(shown(server.at('onHover', broken.indexOf('u32')))).toBe('32-bit unsigned integer')
  })
})

describe('a def of a single-quoted literal', () => {
  // A def's value is put where it is used, still quoted: its use was shown
  // as the codepoint alone, with no def to go to.
  test('is the def where it is used', () => {
    const source = "def lf = '\\n'\nexport func f(c: u8) -> bool => c == lf || c == '\\n'\n"
    const server = serverFor(source)
    const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value
    const start = (location: unknown) => (location as { range: { start: { line: number; character: number } } }).range.start
    const use = source.indexOf('== lf') + 3
    expect(value(server('onHover', use))).toBe('```encantis\ndef lf: u8 = 10\n```')
    expect(start(server('onDefinition', use))).toEqual({ line: 0, character: 4 })
    // Its references are where it is declared and where it is used; the
    // literal written in the body is no use of it.
    expect((server('onReferences', use, { context: { includeDeclaration: true } }) as unknown[]).map(start)).toEqual([{ line: 0, character: 4 }, { line: 1, character: 37 }])
    // The literal itself is still its codepoint, in the def and in the body.
    expect(value(server('onHover', source.indexOf("'\\n'")))).toContain("'\\n':10 = 10")
    expect(value(server('onHover', source.lastIndexOf("'\\n'")))).toContain("'\\n':u8 = 10")
  })
})

describe('a def where it is used', () => {
  // A def's value is put where its name is written, and the checker sees
  // only the value there: the references of a def were its declaration
  // alone, and where the value is an expression ('a' + 1, 1 + 2) its use was
  // the expression's parts, with no def to go to.
  test('is the def, also one whose value is an expression, and each use is a reference', () => {
    const source = "def n = 1 + 2\ndef nxt = 'a' + 1\ndef lf = '\\n':u8\nexport func f(c: u8) -> bool => c == nxt || c == lf || n + n == 6\n"
    const server = serverFor(source)
    const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value
    const start = (location: unknown) => {
      const { line, character } = (location as Location).range.start
      return `${line}:${character}`
    }
    const references = (offset: number) => (server('onReferences', offset, { context: { includeDeclaration: true } }) as unknown[]).map(start)
    const n = [source.indexOf('n + n'), source.indexOf('n == 6')]
    for (const at of [source.indexOf('n ='), ...n]) {
      if (at !== source.indexOf('n =')) expect(value(server('onHover', at))).toBe('```encantis\ndef n: i32 = 3\n```')
      expect(start(server('onDefinition', at))).toBe('0:4')
      expect(references(at)).toEqual(['0:4', '3:55', '3:59'])
    }
    const nxt = source.indexOf('== nxt') + 3
    expect(value(server('onHover', nxt))).toBe('```encantis\ndef nxt: u8 = 98\n```')
    expect(start(server('onDefinition', nxt))).toBe('1:4')
    expect(references(nxt)).toEqual(['1:4', '3:37'])
    const lf = source.indexOf('== lf') + 3
    expect(value(server('onHover', lf))).toBe('```encantis\ndef lf: u8 = 10\n```')
    expect(references(lf)).toEqual(['2:4', '3:49'])
    // What the value holds is shown where the def is declared.
    expect(value(server('onHover', source.indexOf("'a'")))).toContain("'a':97 = 97")
  })

  // A minus before a def's value is taken into it (-k is the literal -5),
  // which starts at the minus: the use, from the minus on, was that literal,
  // and the name with its minus was no name.
  test('is the def where it is negated', () => {
    const source = 'def k = 5\ndef h = 0.5:f64\nexport func f(x: i32) -> f64 => (-k + k - -x) to f64 + -h\n'
    const server = serverFor(source)
    const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value
    const start = (location: unknown) => {
      const { line, character } = (location as Location).range.start
      return `${line}:${character}`
    }
    for (const at of [source.indexOf('-k'), source.indexOf('-k') + 1]) {
      expect(value(server('onHover', at))).toBe('```encantis\ndef k: i32 = 5\n```')
      expect(start(server('onDefinition', at))).toBe('0:4')
    }
    expect((server('onReferences', source.indexOf('-k') + 1, { context: { includeDeclaration: false } }) as unknown[]).map(start)).toEqual(['2:34', '2:38'])
    expect(start(server('onDefinition', source.indexOf('-h') + 1))).toBe('1:4')
    // A negated name of any other kind is the name.
    expect(value(server('onHover', source.indexOf('-x') + 1))).toBe('```encantis\ninput x: i32\n```')
  })

  // The count of a repeated value was shown as its type alone, and what a
  // defer runs was not looked at: a use there was listed among the def's
  // references, with no def to go to from it (nor any other name there).
  test('is the def where it counts a repeated value and where a defer uses it', () => {
    const source = 'def k = 4\ndata buf = mut [0:u8; k]\nglobal g: i32 = 0\nfunc bump(n: i32) { g += n }\nexport func f(x: i32) -> u8 {\n  defer bump(k + x)\n  return buf[0]\n}\n'
    const server = serverFor(source)
    const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value
    const start = (location: unknown) => {
      const { line, character } = (location as Location).range.start
      return `${line}:${character}`
    }
    for (const at of [source.indexOf('; k') + 2, source.indexOf('(k') + 1]) {
      const type = at === source.indexOf('; k') + 2 ? '4' : 'i32'
      expect(value(server('onHover', at))).toBe(`\`\`\`encantis\ndef k: ${type} = 4\n\`\`\``)
      expect(start(server('onDefinition', at))).toBe('0:4')
    }
    expect((server('onReferences', 4, { context: { includeDeclaration: false } }) as unknown[]).map(start)).toEqual(['1:22', '5:13'])
    expect(start(server('onDefinition', source.indexOf('bump(k')))).toBe('3:5')
    expect(value(server('onHover', source.indexOf('+ x') + 2))).toBe('```encantis\ninput x: i32\n```')
  })

  // A range was not looked at, as a value or as what is filled or copied
  // into: a def used as a bound was listed among its references, with no def
  // to go to from it, and the names there (what is ranged, a bound) showed
  // nothing.
  test('is the def where it bounds a range, read or written', () => {
    const source = 'def k = 2\ndata buf = mut [0:u8; 4]\nexport func f(a: u32, s: []u8) -> u32 {\n  buf[0..k] = 7\n  return if let r = s[a..k] { r.len } else { 0 }\n}\n'
    const server = serverFor(source)
    const value = (hover: unknown) => ((hover as Hover).contents as MarkupContent).value
    const start = (location: unknown) => {
      const { line, character } = (location as Location).range.start
      return `${line}:${character}`
    }
    for (const at of [source.indexOf('..k]') + 2, source.lastIndexOf('..k]') + 2]) {
      expect(value(server('onHover', at))).toBe('```encantis\ndef k: i32 = 2\n```')
      expect(start(server('onDefinition', at))).toBe('0:4')
    }
    expect((server('onReferences', 4, { context: { includeDeclaration: false } }) as unknown[]).map(start)).toEqual(['3:9', '4:25'])
    expect(value(server('onHover', source.indexOf('[a..') + 1))).toBe('```encantis\ninput a: u32\n```')
    expect(start(server('onDefinition', source.indexOf('s[a')))).toBe('2:22')
    expect(start(server('onDefinition', source.indexOf('buf[0')))).toBe('1:5')
  })
})

describe('a quoted literal over lines', () => {
  // A string can go on over lines, and an apostrophe in a comment is no
  // quote: a literal after it is still shown.
  test('a string is whole over lines, and an apostrophe in a comment is text', () => {
    const source = "export func g() -> []u8 => \"one\ntwo\"\n/* don't\n'q' */ export func h() -> u8 => 'm'\n"
    const hover = hoverIn(source)
    for (const at of [source.indexOf('one'), source.indexOf('two')]) expect(hover(at)).toContain('"one\\ntwo":[]u8')
    expect(hover(source.indexOf("'q'") + 1)).toBeNull()
    for (const at of [0, 1, 2]) expect(hover(source.indexOf("'m'") + at)).toContain("'m':u8 = 109")
    // What is shown is the string, from its first line to its last.
    const range = (serverFor(source)('onHover', source.indexOf('two')) as Hover).range
    expect(range).toEqual({ start: { line: 0, character: 27 }, end: { line: 1, character: 4 } })
  })
})

// What hover says of a nested function and of what it captures, as the CLI
// does, and where a name given for a comptime function parameter is defined
describe('nested functions in the editor', () => {
  const source = `func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
export func count_over(xs: []u32, limit: u32) -> u32 {
  let n: u32 = 0
  func note(x: u32) {
    if x > limit { n += 1 }
  }
  for x in xs { note(x) }
  return n
}
export func outer(n: u32) -> u32 {
  func g(x: u32) -> u32 => x + n
  return apply(g, 1)
}
test "t" {
  let z: u32 = 1
  func plus(x: u32) -> u32 => x + z
  assert apply(plus, 1) == 2
}
`
  test('hover shows where it is nested, what it captures and where a capture is from', () => {
    const hover = hoverIn(source)
    expect(hover(source.indexOf('note(x: u32)'))).toContain('nested in `count_over`; captures limit, n (writes n)')
    expect(hover(source.indexOf('note(x) }'))).toContain('nested in `count_over`; captures limit, n (writes n)')
    expect(hover(source.indexOf('limit { n'))).toContain('captured from `count_over`')
    expect(hover(source.indexOf('apply(g') + 6)).toContain('nested in `outer`; captures n')
    expect(hover(source.indexOf('apply(plus') + 6)).toContain('nested in `test "t"`; captures z')
  })

  test('definition at a name given for a comptime function parameter', () => {
    const ask = serverFor(source)
    const line = (offset: number) => source.slice(0, offset).split('\n').length - 1
    const def = (offset: number) => (ask('onDefinition', offset) as Location | null)?.range.start.line
    expect(def(source.indexOf('apply(g') + 6)).toBe(line(source.indexOf('func g')))
    expect(def(source.indexOf('apply(plus') + 6)).toBe(line(source.indexOf('func plus')))
  })

  // A nested function in an if, an else or an elif at the top of a test is
  // one as in a loop's body there; a function a test imports is defined at
  // its import; a test's name with a backtick in it keeps its code span whole
  test('hover and definition at a test\'s functions in its blocks and at its imports', () => {
    const blocks = `func apply(comptime f: () -> u32) -> u32 => f()
test "a\`b" {
  let z: u32 = 1
  import "env" "hostg" func hostg() -> u32
  if z == 1 {
    func inif() -> u32 => z
    assert inif() == 1
  } else {
    func inelse() -> u32 => z
    assert inelse() == 1
  }
  if z == 2 {
  } elif z == 1 {
    func inarm() -> u32 => z
    assert inarm() == 1
  }
  func plus(x: u32) -> u32 => x + z
  assert apply(hostg) + plus(1) > 0
}
`
    const hover = hoverIn(blocks)
    const ask = serverFor(blocks)
    const line = (offset: number) => blocks.slice(0, offset).split('\n').length - 1
    const def = (offset: number) => (ask('onDefinition', offset) as Location | null)?.range.start.line
    const refs = (offset: number) => (ask('onReferences', offset, { context: { includeDeclaration: true } }) as Location[] | null)?.map((l) => l.range.start.line)
    expect(hover(blocks.indexOf('inif()'))).toContain('nested in ``test "a`b"``; captures z')
    expect(hover(blocks.indexOf('inif() == 1'))).toContain('nested in ``test "a`b"``; captures z')
    expect(def(blocks.indexOf('inif() == 1'))).toBe(line(blocks.indexOf('func inif')))
    expect(hover(blocks.indexOf('inelse() ->'))).toContain('captures z')
    expect(def(blocks.indexOf('inelse() == 1'))).toBe(line(blocks.indexOf('func inelse')))
    expect(hover(blocks.indexOf('inarm() ->'))).toContain('captures z')
    expect(refs(blocks.indexOf('inarm() ->'))).toEqual([line(blocks.indexOf('func inarm')), line(blocks.indexOf('inarm() == 1'))])
    expect(hover(blocks.indexOf('apply(hostg') + 6)).toContain('func hostg() -> u32')
    expect(def(blocks.indexOf('apply(hostg') + 6)).toBe(line(blocks.indexOf('func hostg')))
    expect(refs(blocks.indexOf('hostg() -> u32'))).toEqual([line(blocks.indexOf('func hostg')), line(blocks.indexOf('apply(hostg'))])
  })

  // A block of an if or an elif anywhere in a statement holds nested
  // functions as a statement's does: a let's value, a returned value, an
  // arrow body, an assert's operand
  test('hover, definition and references at a nested function in an if or elif expression', () => {
    const exprs = `export func m1(z: u32) -> u32 {
  let r: u32 = if z == 1 {
    func a() -> u32 => z + 1
    a()
  } else { 0 }
  return r
}
export func m2(z: u32) -> u32 {
  return if z == 0 {
    0
  } elif z == 1 {
    func b() -> u32 => z
    b()
  } else { 0 }
}
export func m3(z: u32) -> u32 => if z > 0 {
  func c() -> u32 => z
  c()
} else { 0 }
test "exprs" {
  let z: u32 = 1
  let r: u32 = if z == 1 {
    func inlet() -> u32 => z + 1
    inlet()
  } else { 0 }
  assert r == 2
  assert (if z == 0 {
    0
  } elif z == 1 {
    func inelif() -> u32 => z
    inelif()
  } else { 0 }) == 1
}
`
    const hover = hoverIn(exprs)
    const ask = serverFor(exprs)
    const line = (offset: number) => exprs.slice(0, offset).split('\n').length - 1
    const def = (offset: number) => (ask('onDefinition', offset) as Location | null)?.range.start.line
    const refs = (offset: number) => (ask('onReferences', offset, { context: { includeDeclaration: true } }) as Location[] | null)?.map((l) => l.range.start.line)
    expect(hover(exprs.indexOf('a() ->'))).toContain('nested in `m1`; captures z')
    expect(def(exprs.indexOf('a()\n'))).toBe(line(exprs.indexOf('func a')))
    expect(refs(exprs.indexOf('a() ->'))).toEqual([line(exprs.indexOf('func a')), line(exprs.indexOf('a()\n'))])
    expect(hover(exprs.indexOf('b() ->'))).toContain('nested in `m2`; captures z')
    expect(hover(exprs.indexOf('c() ->'))).toContain('nested in `m3`; captures z')
    expect(hover(exprs.indexOf('inlet() ->'))).toContain('nested in `test "exprs"`; captures z')
    expect(def(exprs.indexOf('inlet()\n'))).toBe(line(exprs.indexOf('func inlet')))
    expect(hover(exprs.indexOf('inelif() ->'))).toContain('nested in `test "exprs"`; captures z')
  })

  // A function and an import of one name in a test: the second is refused,
  // at each declaration's own name is that declaration, and a use is the
  // first's
  test('definition at a test\'s function or import whose name the next declaration was refused', () => {
    const funcFirst = `test "t" {
  func c1() -> u32 => 4
  import "env" "c1" func c1() -> u32
  assert c1() == 4
}
`
    const ask = serverFor(funcFirst)
    const line = (text: string, offset: number) => text.slice(0, offset).split('\n').length - 1
    const at = funcFirst.indexOf('c1() -> u32 =>')
    expect((ask('onDefinition', at) as Location | null)?.range.start.line).toBe(line(funcFirst, at))
    expect((ask('onReferences', at, { context: { includeDeclaration: true } }) as Location[] | null)?.map((l) => l.range.start.line)).toEqual([line(funcFirst, at), line(funcFirst, funcFirst.indexOf('c1() == 4'))])
    const importFirst = `test "t" {
  import "env" "c1" func c1() -> u32
  func c1() -> u32 => 4
  assert c1() == 4
}
`
    const ask2 = serverFor(importFirst)
    const imported = importFirst.indexOf('c1() -> u32\n')
    expect((ask2('onDefinition', imported) as Location | null)?.range.start.line).toBe(line(importFirst, imported))
  })

  // A nested function in a generic's body is one in each instance: hover
  // names the generic and what it captures, the same in each
  test('hover at a nested function of a generic says once what it captures', () => {
    const generic = `func gapply(comptime f: (u32) -> u32, x: u32) -> u32 {
  let v: u32 = x
  func gh(y: u32) -> u32 => f(y + v)
  return gh(x)
}
func modf(x: u32) -> u32 => x + 1
func dbl(x: u32) -> u32 => x * 2
export func usemod(n: u32) -> u32 => gapply(dbl, n) + gapply(modf, 2)
`
    const hover = hoverIn(generic)
    const shown = hover(generic.indexOf('gh(y'))
    expect(shown).toEndWith('nested in `gapply`; captures v')
  })

  // A name only a test declares, given for a comptime function parameter
  // outside the test, is no function there (12.4): hover finds nothing
  test('hover at a comptime argument that names a function only a test declares', () => {
    const only = `func apply(comptime k: () -> u32) -> u32 => k()
test "declares tf" {
  func tf() -> u32 => 2
  assert apply(tf) == 2
}
export func below() -> u32 => apply(tf)
`
    const hover = hoverIn(only)
    const ask = serverFor(only)
    expect(hover(only.lastIndexOf('apply(tf') + 6)).toBeNull()
    expect(ask('onDefinition', only.lastIndexOf('apply(tf') + 6)).toBeNull()
    expect(hover(only.indexOf('apply(tf') + 6)).toContain('func tf() -> u32')
  })

  // A test's data and def are its own: in the test they are the test's, and
  // module code after it has the module's, also for references
  test('hover and references at a test\'s data and def named like the module\'s', () => {
    const named = `data buf = [1:u8, 2, 3]
def k = 4
test "takes" {
  data buf = [9:u16, 9]
  def k = 5
  assert buf[1] == 9 && k == 5
}
export func below() -> u32 => buf[2] as u32 + k
`
    const hover = hoverIn(named)
    const ask = serverFor(named)
    const line = (offset: number) => named.slice(0, offset).split('\n').length - 1
    const refs = (offset: number) => (ask('onReferences', offset, { context: { includeDeclaration: true } }) as Location[] | null)?.map((l) => l.range.start.line)
    expect(hover(named.indexOf('buf[1]'))).toContain('*[2]u16')
    expect(hover(named.indexOf('k = 5'))).toContain('= 5')
    expect(hover(named.indexOf('buf[2]'))).toContain('*[3]u8')
    expect(refs(named.indexOf('buf ='))).toEqual([0, line(named.indexOf('buf[2]'))])
    expect(refs(named.indexOf('buf = [9'))).toEqual([line(named.indexOf('buf = [9')), line(named.indexOf('buf[1]'))])
  })

  // A test's function refused the name of the module's (several functions
  // share it) or of an import leaves the module's declaration its own
  // definition and references (sixth review)
  test('the module\'s declaration keeps its own references where a test\'s of the name is refused', () => {
    const refused = `func hash(k: u32) -> u32 => k
func hash(k: u64) -> u32 => 1
import "env" "log" func log(x: u32)
test "declares names it cannot" {
  func hash(k: f64) -> f64 => k
  import "env" "warn" func log(x: f32, y: f32)
  assert hash(1.0) == 1.0
}
export func m() -> u32 {
  log(1)
  return hash(2:u32)
}
`
    const ask = serverFor(refused)
    const hover = hoverIn(refused)
    const line = (offset: number) => refused.slice(0, offset).split('\n').length - 1
    const def = (offset: number) => (ask('onDefinition', offset) as Location | null)?.range.start.line
    const refs = (offset: number) => (ask('onReferences', offset, { context: { includeDeclaration: true } }) as Location[] | null)?.map((l) => l.range.start.line)
    expect(def(refused.indexOf('hash(k: u32)'))).toBe(0)
    expect(refs(refused.indexOf('hash(k: u32)'))).toEqual([0, line(refused.indexOf('hash(2'))])
    expect(refs(refused.indexOf('log(x: u32)'))).toEqual([2, line(refused.indexOf('log(1)'))])
    expect(hover(refused.indexOf('hash(k: f64)'))).toContain('func hash(k: f64) -> f64')
  })

  // A data block or a def only tests declare is no name of module code
  // after them, in the language server as in the CLI (sixth review)
  test('module code finds no test\'s data or def by its name', () => {
    const data = `test "one" {
  data buf = [9:u16, 9]
  def k = 5
  assert buf[1] == 9 && k == 5
}
test "two" {
  data buf = [7:u8, 7, 7]
  def k = 6
  assert buf[2] == 7 && k == 6
}
export func below() -> u32 => buf[0] as u32 + k
`
    const ask = serverFor(data)
    expect(ask('onDefinition', data.indexOf('buf[0]'))).toBeNull()
    expect(ask('onDefinition', data.lastIndexOf('k\n'))).toBeNull()
    expect(ask('onReferences', data.indexOf('buf[0]'), { context: { includeDeclaration: true } })).toBeNull()
    expect((ask('onDefinition', data.indexOf('buf[2]')) as Location | null)?.range.start.line).toBe(6)
  })

  // A nested function in a generic's body is shown in the generic's terms,
  // with its signature in each instance where that is another (sixth review)
  test('hover at a nested function of a generic lists its signature in each instance', () => {
    const typed = `func gapply(comptime T: type, comptime f: (T) -> T, x: T) -> T {
  let v: T = x
  func gh(y: T) -> T => f(y) + v
  return gh(x)
}
func modf(x: u32) -> u32 => x + 1
func bf(x: u64) -> u64 => x
export func m() -> u32 => gapply(u32, modf, 2) + gapply(u64, bf, 3) to u32
`
    const shown = hoverIn(typed)(typed.indexOf('gh(y'))
    expect(shown).toContain('func gh(y: u32) -> u32')
    expect(shown).toEndWith('nested in `gapply`; captures v\n\n- in `gapply(T = u32, f = modf)`: `func(y: u32) -> u32`\n- in `gapply(T = u64, f = bf)`: `func(y: u64) -> u64`')
  })

  // A generic's call is the generic the checker found, also where a second
  // generic of its name, declared or imported, was refused: its references
  // and highlights hold the call (seventh review)
  test('a generic\'s call is the first generic of the name where a second is refused', () => {
    const twice = `func apply(comptime k: () -> u32) -> u32 => k()
func apply(comptime k: () -> u32) -> u32 => k() + 1
func one() -> u32 => 1
export func m() -> u32 => apply(one)
`
    const ask = serverFor(twice)
    const call = twice.indexOf('apply(one')
    const lines = (found: unknown) => (found as { range: { start: { line: number } } }[] | null)?.map((l) => l.range.start.line)
    expect(lines(ask('onReferences', call, { context: { includeDeclaration: true } }))).toEqual([0, 3])
    expect(lines(ask('onDocumentHighlight', call))).toEqual([0, 3])
    expect((ask('onDefinition', call) as Location | null)?.range.start.line).toBe(0)
    expect(lines(ask('onReferences', twice.indexOf('apply(comptime k: () -> u32) -> u32 => k() + 1'), { context: { includeDeclaration: true } }))).toEqual([1])
  })

  // The signature of each instance of a generic's nested function is code,
  // which markdown reads nothing in (seventh review)
  test('the signatures hover lists for instances are code', () => {
    const pointers = `func gapply(comptime T: type, x: T) -> u32 {
  func gh(a: [*]T, b: [*]T) -> u32 => 1
  return gh(8 as [*]T, 8 as [*]T)
}
export func agree2() -> u32 => gapply(u32, 2) + gapply(u64, 3)
`
    const shown = hoverIn(pointers)(pointers.indexOf('gh(a'))
    expect(shown).toContain('- in `gapply(T = u32)`: `func(a: [*]u32, b: [*]u32) -> u32`')
  })

  // A method call x.f() is the function the checker found for the call
  // f(x) it stands for: the first generic of a name where a second is
  // refused, and a generic's own nested function, not a test's function of
  // its name (eighth review)
  test('a method call is the function the checker found for it', () => {
    const lines = (found: unknown) => (found as { range: { start: { line: number } } }[] | null)?.map((l) => l.range.start.line)
    const refused = `func apply(comptime T: type, x: T) -> T => x
func apply(comptime T: type, x: T) -> T => x + 1
export func m() -> u32 => apply(u32, 1) +
  (2:u32).apply(u32)
`
    const ask = serverFor(refused)
    const call = refused.indexOf('apply(u32)\n')
    expect((ask('onDefinition', call) as Location | null)?.range.start.line).toBe(0)
    expect(lines(ask('onReferences', call, { context: { includeDeclaration: true } }))).toEqual([0, 2, 3])
    expect(lines(ask('onDocumentHighlight', call))).toEqual([0, 2, 3])
    const nested = `func gen(comptime T: type, x: T) -> T {
  func other(y: T) -> T => y
  return x.other()
}
export func a() -> u32 => gen(u32, 1)
test "t" {
  func other(x: u32) -> u32 => x + 1
  assert other(1) == 2 && gen(u32, 3) == 3
}
`
    const askNested = serverFor(nested)
    const method = nested.indexOf('other()')
    expect((askNested('onDefinition', method) as Location | null)?.range.start.line).toBe(1)
    expect(lines(askNested('onReferences', method, { context: { includeDeclaration: true } }))).toEqual([1, 2])
    expect(lines(askNested('onReferences', nested.indexOf('other(1)'), { context: { includeDeclaration: true } }))).toEqual([6, 7])
  })

  // A test's function or import refused its name shows its own type, as
  // encantis hover does (eighth review)
  test('hover at a test\'s function or import refused its name shows its own type', () => {
    const source = `func hash(k: u32) -> u32 => k
func hash(k: u64) -> u32 => 1
import "env" "log" func log(x: u32)
test "a" {
  func log(x: f32, y: f32) {}
  assert true
}
test "b" {
  import "env" "warn" func log(x: f64)
  import "env" "h" func hash(k: f32) -> f32
  assert true
}
export func m() -> u32 {
  log(1)
  return hash(2:u32)
}
`
    const at = hoverIn(source)
    expect(at(source.indexOf('log(x: f32'))).toContain('func log(x: f32, y: f32)')
    expect(at(source.indexOf('log(x: f64'))).toContain('func log(x: f64)')
    expect(at(source.indexOf('hash(k: f32'))).toContain('func hash(k: f32) -> f32')
    expect(at(source.indexOf('log(1)'))).toContain('func log(x: u32)')
  })

  // A test's import or function refused a global's name is no name: module
  // code's use of the global, and the global's import, are the global's
  test('a test\'s import refused a global\'s name leaves the global its uses', () => {
    const source = `import "env" "g" global g: u32
global sg: u32 = 3
export func f() -> u32 => g + sg
test "t" {
  func g() -> u32 => 1
  import "env" "x" func g(x: u32) -> u32
  import "env" "y" func sg()
  assert true
}
`
    const at = hoverIn(source)
    expect(at(source.indexOf('g + sg'))).toContain('g: u32')
    expect(at(source.indexOf('g + sg'))).not.toContain('func')
    expect(at(source.indexOf('sg\n'))).toContain('global sg: u32')
    expect(at(source.indexOf('g: u32'))).toContain('global g: u32')
    const ask = serverFor(source)
    expect(ask('onDefinition', source.indexOf('g + sg'))).toMatchObject({ range: { start: { line: 0, character: 24 }, end: { line: 0, character: 25 } } })
  })

  // A test's function and import of one name, both refused it (a name
  // several functions of the module share, an import's, a generic's): each
  // shows its own type, as encantis hover does (ninth review)
  test('a test\'s function and import refused one name each show their own type', () => {
    const source = `func hash(k: u32) -> u32 => k
func hash(k: u64) -> u32 => 1
import "env" "log" func log(x: u32)
func pick(comptime T: type, a: T) -> T => a
test "t" {
  func hash(k: i64) -> i64 => k
  import "env" "hash" func hash(z: f64) -> f64
  import "env" "warn" func log(x: f64)
  func log(x: f32, y: f32) {}
  func pick(x: u64) -> u64 => x
  import "env" "pick" func pick(y: f32) -> f32
  assert true
}
export func m() -> u32 {
  log(1)
  return hash(2:u32) + pick(u32, 3)
}
`
    const at = hoverIn(source)
    expect(at(source.indexOf('hash(k: i64'))).toContain('func hash(k: i64) -> i64')
    expect(at(source.indexOf('hash(z'))).toContain('func hash(z: f64) -> f64')
    expect(at(source.indexOf('log(x: f64'))).toContain('func log(x: f64)')
    expect(at(source.indexOf('log(x: f32'))).toContain('func log(x: f32, y: f32)')
    expect(at(source.indexOf('pick(x'))).toContain('func pick(x: u64) -> u64')
    expect(at(source.indexOf('pick(y'))).toContain('func pick(y: f32) -> f32')
    const ask = serverFor(source)
    expect((ask('onDefinition', source.indexOf('hash(k: i64')) as Location | null)?.range.start.line).toBe(5)
  })

  // A test's import whose name the last item of its group of the name took
  // (a global, the test's second name) is not the name: the global's import
  // is not that function (ninth review)
  test('a grouped import\'s function whose name a later global took is not found by its name', () => {
    const source = `test "t" {
  import "env" ("x" func now() -> u32 "z" global now: u32)
  assert true
}
test "u" {
  import "env" ("a" func two(x: u64) -> u64 "b" func two() -> u32)
  assert true
}
`
    const at = hoverIn(source)
    expect(at(source.indexOf('now: u32'))).toBeNull()
    // One whose later item of the name is a function is its own
    expect(at(source.indexOf('two(x'))).toContain('func two(x: u64) -> u64')
    const ask = serverFor(source)
    const def = ask('onDefinition', source.indexOf('two(x')) as Location | null
    expect(def?.range.start).toEqual({ line: 5, character: 25 })
  })
})

test('hover explains all four conversion keywords', () => {
  const source = 'func f(raw: u32, x: f32) -> f64 => (raw asbits f32) as f64 + (x within u32) to f64'
  const hover = hoverIn(source)
  expect(hover(source.indexOf('asbits f32'))).toContain('Reinterpret')
  expect(hover(source.indexOf('as f64'))).toContain('Widen')
  expect(hover(source.indexOf('within u32'))).toContain('saturate')
  expect(hover(source.indexOf('to f64'))).toContain('Convert')
})

// A break or continue and the do or loop it goes to are highlighted together,
// so that wrapping code in a do never changes what a bare break does unseen;
// its hover says where it goes, and a label is a name to go to and rename.
describe('break and continue in the editor', () => {
  const source = `export func f(n: u32) -> u32 {
  let s: u32 = 0
  for i in n {
    do inland {
      for j in i {
        break inland when j == 3
      }
      s += i
    }
    do {
      break when i == 2
      continue when i == 3
      s += 1
    }
  }
  loop again {
    s += 1
    continue again when s < 10
    break
  }
  return s
}
`
  const ask = serverFor(source)
  type Place = { range: { start: { line: number; character: number }; end: { character: number } } }
  const places = (found: unknown) => (found as Place[] | null)?.map((p) => `${p.range.start.line}:${p.range.start.character}-${p.range.end.character}`)
  const hover = hoverIn(source)

  test('a named break highlights its do, the do\'s closing brace, and itself', () => {
    expect(places(ask('onDocumentHighlight', source.indexOf('break inland')))).toEqual(['3:4-6', '3:7-13', '8:4-5', '5:8-13', '5:14-20'])
    // and from the label, and from the do: the same
    expect(places(ask('onDocumentHighlight', source.indexOf('inland when')))).toEqual(places(ask('onDocumentHighlight', source.indexOf('break inland'))))
    expect(places(ask('onDocumentHighlight', source.indexOf('do inland')))).toEqual(places(ask('onDocumentHighlight', source.indexOf('break inland'))))
  })

  test('an unnamed break in a do in a loop goes to the do, and a continue past it to the loop', () => {
    expect(places(ask('onDocumentHighlight', source.indexOf('break when i == 2')))).toEqual(['9:4-6', '13:4-5', '10:6-11'])
    expect(places(ask('onDocumentHighlight', source.indexOf('continue when i == 3')))).toEqual(['2:2-5', '14:2-3', '11:6-14'])
    // the for's keyword: its own continue, not the do's break or the inner for's
    expect(places(ask('onDocumentHighlight', source.indexOf('for i')))).toEqual(['2:2-5', '14:2-3', '11:6-14'])
  })

  test('a do or loop highlights every break and continue that goes to it', () => {
    expect(places(ask('onDocumentHighlight', source.indexOf('loop again')))).toEqual(['15:2-6', '15:7-12', '19:2-3', '17:4-12', '17:13-18', '18:4-9'])
  })

  test('the hover of a break or continue says where it goes', () => {
    expect(hover(source.indexOf('break inland'))).toBe('leaves `do inland` (line 4)')
    expect(hover(source.indexOf('break when i == 2'))).toBe('leaves `do` (line 10)')
    expect(hover(source.indexOf('continue when i == 3'))).toBe('next pass of `for i` (line 3)')
    expect(hover(source.indexOf('again when'))).toBe('next pass of `loop again` (line 16)')
  })

  test('a while let is one loop: the break that ends it is nobody\'s', () => {
    const walk = `type Node = (next: ?*Node, v: u32)
export func f(at: ?*Node) {
  while let n = at {
    at = n.next
    continue when n.v == 1
    break when n.v == 2
  }
}
`
    const wanted = ['2:2-7', '6:2-3', '4:4-12', '5:4-9']
    for (const at of ['while', 'break', 'continue']) expect(places(serverFor(walk)('onDocumentHighlight', walk.indexOf(at)))).toEqual(wanted)
    expect(hoverIn(walk)(walk.indexOf('break'))).toBe('leaves `while` (line 3)')
    expect(hoverIn(walk)(walk.indexOf('n.v'))).toContain('*Node')
    expect(hoverIn(walk)(walk.indexOf('}'))).toBeFalsy()
  })

  test('a label goes to its do or loop, and is renamed with the branches that name it', () => {
    expect((ask('onDefinition', source.indexOf('inland when')) as Location | null)?.range.start).toEqual({ line: 3, character: 7 })
    expect((ask('onPrepareRename', source.indexOf('again when')) as { placeholder: string } | null)?.placeholder).toBe('again')
    const lines = (found: unknown) => (found as Place[] | null)?.map((p) => `${p.range.start.line}:${p.range.start.character}`)
    expect(lines(ask('onReferences', source.indexOf('inland when'), { context: { includeDeclaration: true } }))).toEqual(['3:7', '5:14'])
    expect(lines(ask('onReferences', source.indexOf('do inland') + 3, { context: { includeDeclaration: false } }))).toEqual(['5:14'])
  })

  test('after break, the labels around it are offered first; after continue, the loops\' only', () => {
    const labels = (at: number) => (ask('onCompletion', at) as { label: string; sortText?: string }[]).filter((i) => i.sortText?.startsWith('0') && ['inland', 'again'].includes(i.label)).map((i) => i.label)
    expect(labels(source.indexOf('inland when'))).toEqual(['inland'])
    expect(labels(source.indexOf('again when'))).toEqual(['again'])
    const keywords = (ask('onCompletion', source.indexOf('break\n')) as { label: string }[]).map((i) => i.label)
    expect(keywords).toContain('do')
  })

  test('a label after a comment, and a label named assert or test, are labels all the same', () => {
    const commented = `export func f(n: u32) -> u32 {
  do d {
    break /* out */ d when n == 0
    return 1
  }
  do assert {
    break assert when n == 1
  }
  do test {
    break test
  }
  return 0
}
`
    const at = serverFor(commented)
    const label = commented.indexOf('d when')
    expect(hoverIn(commented)(label)).toBe('leaves `do d` (line 2)')
    expect((at('onDefinition', label) as Location | null)?.range.start).toEqual({ line: 1, character: 5 })
    expect(places(at('onDocumentHighlight', label))).toEqual(['1:2-4', '1:5-6', '4:2-3', '2:4-9', '2:20-21'])
    for (const name of ['assert', 'test']) {
      const use = commented.indexOf(`break ${name}`) + 6
      expect((at('onPrepareRename', use) as { placeholder: string } | null)?.placeholder).toBe(name)
    }
  })

  test('a name inside a do has its hover', () => {
    expect(hover(source.indexOf('s += i'))).toContain('s: u32')
  })

  test('a name is still highlighted as a name', () => {
    expect(places(ask('onDocumentHighlight', source.indexOf('s += i')))?.length).toBeGreaterThan(2)
  })
})

describe('a global declared with no value (#579)', () => {
  const source = `type Rng = (state: u32)
// set by init
global gen: *mut Rng
export func init(p: *mut Rng) { gen = p }
export func draw() -> u32 {
  let g = gen
  return gen.state + g.state
}
`
  const ask = serverFor(source)

  test('hovers as it is declared, where it is declared and read', () => {
    for (const at of ['gen: ', 'gen = p', 'gen.state']) {
      const shown = hoverIn(source)(source.indexOf(at))
      expect([at, shown]).toEqual([at, expect.stringContaining('global gen: *mut Rng')])
      expect(shown).toContain('set by init')
    }
  })

  test('is completed, and so are the fields of what it points to', () => {
    const labels = (at: number) => (ask('onCompletion', at) as { label: string }[]).map((i) => i.label)
    expect(labels(source.indexOf('gen.state') + 4)).toContain('state')
    expect(labels(source.indexOf('let g = gen') + 11)).toContain('gen')
  })

  test('is found where it is used', () => {
    const found = ask('onReferences', source.indexOf('gen: '), { context: { includeDeclaration: true } }) as { range: { start: { line: number } } }[]
    expect(found.map((l) => l.range.start.line).sort()).toEqual([2, 3, 5, 6])
  })
})
