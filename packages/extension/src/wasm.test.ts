// The Rust server and compiler as the extensions run them (src/wasm.ts): the
// server on no transport, and what is done where the compiler stops.

import { beforeAll, describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { CompilerStopped, compileProgram, LanguageServer, loadWasm, type Message } from './wasm'

// What `bun run build:ext` (scripts/wasm.ts) builds
beforeAll(() => loadWasm(readFileSync(join(import.meta.dir, '../wasm/encantis_wasm_bg.wasm'))))

type Sent = { id?: number; method?: string; result?: unknown; error?: { message: string }; params?: { uri: string; diagnostics: { message: string }[] } }

// A client of a server: what it sends, and what it was sent
function client(readFile?: (path: string) => string | null) {
  const server = new LanguageServer(readFile)
  let nextId = 1
  const send = (message: Message): Sent[] => server.handle(message).map(text => JSON.parse(text) as Sent)
  const api = {
    notify: (method: string, params: unknown) => send({ jsonrpc: '2.0', method, params } as Message),
    request: (method: string, params: unknown) => {
      const id = nextId++
      const answer = send({ jsonrpc: '2.0', id, method, params } as Message).find(m => m.id === id && m.method === undefined)
      if (!answer) throw new Error(`${method} was not answered`)
      return answer
    },
    open: (uri: string, text: string) => api.notify('textDocument/didOpen', { textDocument: { uri, languageId: 'encantis', version: 1, text } }),
    change: (uri: string, version: number, contentChanges: unknown[]) => api.notify('textDocument/didChange', { textDocument: { uri, version }, contentChanges }),
  }
  api.request('initialize', { processId: null, rootUri: null, capabilities: {} })
  api.notify('initialized', {})
  return api
}

const diagnosticsOf = (sent: Sent[], uri: string) =>
  sent.filter(m => m.method === 'textDocument/publishDiagnostics' && m.params?.uri === uri).at(-1)?.params?.diagnostics.map(d => d.message)

// Source the compiler does not get through: an expression of 200000 terms,
// which it recurses into, deeper than any stack it has
const endless = `export func f(x: i32) -> i32 => ${Array.from({ length: 200000 }, () => 'x').join(' + ')}\n`

describe('the server', () => {
  test('checks a document, reading what it imports from the disk it is given', () => {
    const asked: string[] = []
    const c = client(path => {
      asked.push(path)
      return path === '/w/util.ents' ? 'export func add(a: i32, b: i32) -> i32 => a + b\n' : null
    })
    const sent = c.open('file:///w/main.ents', 'import "./util" ("add" func add(a: i32, b: i32) -> i32)\nexport func f() -> i32 => add(1, nope)\n')
    expect(diagnosticsOf(sent, 'file:///w/main.ents')).toEqual(["unknown identifier 'nope'"])
    expect(asked).toContain('/w/util.ents')
  })

  test('without a disk asks the client for a file, and for the files of the workspace', () => {
    const server = new LanguageServer()
    const send = (message: unknown) => server.handle(message as Message).map(text => JSON.parse(text) as Sent & { params?: unknown })
    send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { capabilities: {} } })
    const uri = 'vscode-vfs://github/o/r/main.ents'
    const opened = send({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { uri, languageId: 'encantis', version: 1, text: 'import "./util" ("add" func add(a: i32, b: i32) -> i32)\n' } } })
    const read = opened.find(m => m.method === 'encantis/readFile')
    expect(read?.params as unknown).toEqual(['vscode-vfs://github/o/r/util.ents'])
    const symbols = send({ jsonrpc: '2.0', id: 2, method: 'workspace/symbol', params: { query: '' } })
    expect(symbols.some(m => m.method === 'encantis/findFiles')).toBe(true)
  })

  test('goes on where a document stops the compiler, and says so at that document', () => {
    const c = client()
    const [good, bad] = ['file:///w/good.ents', 'file:///w/bad.ents']
    c.open(good, 'export func one() -> i32 => 1\n\nexport func two() -> i32 => one() + 1\n')
    // An edit of some lines, which the server started again has to be given
    expect(diagnosticsOf(c.change(good, 2, [{ range: { start: { line: 1, character: 0 }, end: { line: 2, character: 12 } }, text: 'export func uno() -> i32 => zzz\nexport func ' }]), good)).toEqual(["unknown identifier 'zzz'"])

    const stopped = c.open(bad, endless)
    expect(diagnosticsOf(stopped, bad)?.[0]).toStartWith('Internal compiler error: the Encantis compiler stopped: ')
    // The other document is the new server's, as it was edited
    expect(diagnosticsOf(stopped, good)).toEqual(["unknown identifier 'zzz'"])
    const hover = c.request('textDocument/hover', { textDocument: { uri: good }, position: { line: 2, character: 14 } })
    expect(JSON.stringify(hover.result)).toContain('func two() -> i32')
    expect(diagnosticsOf(c.change(good, 3, [{ range: { start: { line: 1, character: 28 }, end: { line: 1, character: 31 } }, text: 'one()' }]), good)).toEqual([])

    // Nothing is known of the document that stopped it, until it changes
    expect(c.request('textDocument/hover', { textDocument: { uri: bad }, position: { line: 0, character: 13 } }).result).toBeNull()
    expect(diagnosticsOf(c.change(bad, 2, [{ range: { start: { line: 0, character: 13 }, end: { line: 0, character: 13 } }, text: 'g' }]), bad)?.[0]).toStartWith('Internal compiler error: ')
    expect(diagnosticsOf(c.change(bad, 3, [{ text: 'export func f() -> i32 => nope\n' }]), bad)).toEqual(["unknown identifier 'nope'"])
    expect(JSON.stringify(c.request('textDocument/hover', { textDocument: { uri: bad }, position: { line: 0, character: 13 } }).result)).toContain('func f() -> i32')

    // Closed while the server did not have it: its diagnostic goes
    c.change(bad, 4, [{ text: endless }])
    expect(diagnosticsOf(c.notify('textDocument/didClose', { textDocument: { uri: bad } }), bad)).toEqual([])
    expect(JSON.stringify(c.request('textDocument/hover', { textDocument: { uri: good }, position: { line: 2, character: 14 } }).result)).toContain('func two() -> i32')
  })
})

describe('the compiler', () => {
  test('says which files it has not got', () => {
    const main = 'import "./util" ("add" func add(a: i32, b: i32) -> i32)\nexport func f() -> i32 => add(1, 2)\n'
    expect(compileProgram('/w/main.ents', false, () => undefined)).toEqual({ missing: ['/w/main.ents'] })
    expect(compileProgram('/w/main.ents', false, p => (p === '/w/main.ents' ? main : undefined))).toEqual({ missing: ['/w/util.ents'] })
    expect(compileProgram('/w/main.ents', false, p => (p === '/w/main.ents' ? main : null))).toEqual({ error: expect.stringContaining('Module not found: /w/util.ents') })
  })

  test('compiles again after a program stopped it', () => {
    expect(() => compileProgram('/w/a.ents', false, () => endless)).toThrow(CompilerStopped)
    expect(compileProgram('/w/a.ents', false, () => 'export func one() -> i32 => 1\n')).toEqual({ wat: expect.stringContaining('(export "one"') })
  })
})
