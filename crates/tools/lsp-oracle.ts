// Drives the TypeScript language server (packages/lsp/src/serve.ts) through
// scripted sessions and keeps every message in and out, for the Rust server
// (crates/encantis-lsp) to be given the same messages and compared with
// (`cargo run --release -p encantis-lsp --example lsp_replay`).
//
//   bun crates/tools/lsp-oracle.ts [--only <part of a path>] [--places <n>] [--out <dir>]
//
// The server runs in this process, on a real connection (vscode-languageserver
// over two streams), so that what is compared is what a client is sent: the
// JSON-RPC answers, errors and notifications, and the requests the server
// makes of the client.
//
// One file a session in target/oracle/lsp/driver/ (gzipped), one JSON object
// a line:
//   { session, kind: "driver", web }    first
//   { in: message }                     a message of the client, in order
//   { out: message }                    a message of the server
//   { host, arg, result }               what the server read that it was not
//                                       given: readFile (a path), findFiles
// A session is of one .ents file of examples/, lib/ and the compiler's
// fixtures: it is opened, every feature is asked for, at the places
// identifiers start (--places: at most that many of them, spread over the
// file; all of them by default) and of the whole document; then it is edited
// (a line deleted, a syntax error written and taken out again, a name
// renamed by an edit of the text) and asked again each time. A file that
// imports source files is also asked with what it imports open and edited.
// The files of examples/modular are asked once more as a web editor's
// (vscode-vfs:), where the server asks the client for the files
// (encantis/readFile, encantis/findFiles).
//
// A message is sent when the server has gone quiet after the one before, so
// that what a message is answered with does not depend on timing.
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { PassThrough } from 'node:stream'
import { pathToFileURL } from 'node:url'
import { createConnection, ProposedFeatures } from 'vscode-languageserver/node'
import { type ServerOptions, startServer } from '../../packages/lsp/src/serve'

const repo = resolve(import.meta.dir, '../..')
const arg = (name: string) => {
  const at = process.argv.indexOf(name)
  return at >= 0 ? process.argv[at + 1] : undefined
}
const only = arg('--only')
const mostPlaces = Number(arg('--places') ?? Infinity)
const outDir = resolve(arg('--out') ?? join(repo, 'target/oracle/lsp/driver'))

type Message = { jsonrpc: '2.0'; id?: number | string; method?: string; params?: unknown; result?: unknown; error?: unknown }
type Line = Record<string, unknown>

const turn = () => new Promise<void>((done) => setImmediate(done))

// A server on a connection of its own. `web`: the files are the client's,
// which answers encantis/readFile and encantis/findFiles from `files`.
function serve(files: { read: (path: string) => string | null; found: string[]; web?: Map<string, string> }) {
  const lines: Line[] = []
  const toServer = new PassThrough()
  const fromServer = new PassThrough()
  const connection = createConnection(ProposedFeatures.all, toServer, fromServer)
  const logged = <T>(host: string, arg: unknown, result: T): T => {
    lines.push({ host, arg, result })
    return result
  }
  const options: ServerOptions = files.web
    ? {
        readUri: (uri) => connection.sendRequest<string | null>('encantis/readFile', uri),
        findFiles: () => connection.sendRequest<string[]>('encantis/findFiles'),
      }
    : {
        readFile: async (path) => logged('readFile', path, files.read(path)),
        findFiles: async (folders) => logged('findFiles', folders, files.found),
      }
  startServer(connection, options)

  let last = 0
  let turns = 0
  const answered = new Set<number | string>()
  const write = (message: Message) => {
    lines.push({ in: message })
    const text = JSON.stringify(message)
    toServer.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`)
  }
  let buffer = Buffer.alloc(0)
  fromServer.on('data', (chunk: Buffer) => {
    buffer = Buffer.concat([buffer, chunk])
    for (;;) {
      const head = buffer.indexOf('\r\n\r\n')
      if (head < 0) return
      const length = Number(/Content-Length: (\d+)/.exec(buffer.subarray(0, head).toString())?.[1])
      if (buffer.length < head + 4 + length) return
      const message = JSON.parse(buffer.subarray(head + 4, head + 4 + length).toString()) as Message
      buffer = buffer.subarray(head + 4 + length)
      lines.push({ out: message })
      last = turns
      if (message.method === undefined && message.id !== undefined) answered.add(message.id)
      // The client's answers, as VS Code's web extension gives them
      if (message.method === 'encantis/readFile') {
        const uri = (message.params as string[])[0]
        write({ jsonrpc: '2.0', id: message.id, result: files.web?.get(uri) ?? null })
      } else if (message.method === 'encantis/findFiles') {
        write({ jsonrpc: '2.0', id: message.id, result: files.found })
      }
    }
  })

  let nextId = 1
  return {
    lines,
    // Sends a message and waits until the server has answered it and gone quiet
    async send(method: string, params?: unknown, request = true): Promise<void> {
      const id = request ? nextId++ : undefined
      write({ jsonrpc: '2.0', ...(id !== undefined ? { id } : {}), method, ...(params !== undefined ? { params } : {}) })
      last = turns
      for (let waited = 0; waited < 200000; waited++) {
        await turn()
        turns++
        if ((id === undefined || answered.has(id)) && turns - last >= 12) return
      }
      throw new Error(`the server did not go quiet after ${method}`)
    },
  }
}

// --- What is asked ---

const position = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  return { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
}

// Where identifiers start
function identifiers(text: string): { at: number; name: string }[] {
  return [...text.matchAll(/[A-Za-z_][A-Za-z0-9_-]*/g)].map((m) => ({ at: m.index as number, name: m[0] }))
}

// At most `most` of a list, spread over it
function spread<T>(list: T[], most: number): T[] {
  if (list.length <= most) return list
  const taken: T[] = []
  for (let i = 0; i < most; i++) taken.push(list[Math.floor((i * list.length) / most)])
  return taken
}

type Server = ReturnType<typeof serve>

// Every feature at the places of a text. `full`: at every identifier (up to
// --places); else at a few, as after each edit.
async function ask(s: Server, uri: string, text: string, full: boolean): Promise<void> {
  const doc = { textDocument: { uri } }
  await s.send('textDocument/documentSymbol', doc)
  await s.send('textDocument/semanticTokens/full', doc)
  await s.send('textDocument/inlayHint', { ...doc, range: { start: { line: 0, character: 0 }, end: position(text, text.length) } })
  await s.send('textDocument/inlayHint', { ...doc, range: { start: { line: 3, character: 0 }, end: { line: 12, character: 0 } } })
  await s.send('textDocument/documentLink', doc)
  await s.send('textDocument/formatting', { ...doc, options: { tabSize: 2, insertSpaces: true } })
  await s.send('workspace/symbol', { query: '' })
  const names = identifiers(text)
  await s.send('workspace/symbol', { query: (names[Math.floor(names.length / 2)]?.name ?? 'a').slice(0, 2) })
  const places = spread(names, full ? mostPlaces : 24)
  for (const { at } of places) {
    const where = { ...doc, position: position(text, at) }
    await s.send('textDocument/hover', where)
    await s.send('textDocument/definition', where)
    await s.send('textDocument/references', { ...where, context: { includeDeclaration: at % 2 === 0 } })
    await s.send('textDocument/documentHighlight', where)
    await s.send('textDocument/prepareRename', where)
  }
  // Inside words and between them: hover and signature help anywhere
  for (let at = 0; at < text.length; at += full ? 7 : 97) {
    const where = { ...doc, position: position(text, at) }
    await s.send('textDocument/hover', where)
    await s.send('textDocument/signatureHelp', where)
  }
  // Completion: after a point, in arguments, at a name, in a word
  const points = [...text.matchAll(/[.(,]/g)].map((m) => (m.index as number) + 1)
  const inWords = names.filter((_, i) => i % 3 === 0).map((n) => n.at + Math.min(2, n.name.length))
  for (const at of [...spread(points, full ? 40 : 6), ...spread(inWords, full ? 30 : 6), ...spread(names.map((n) => n.at), full ? 20 : 4)]) {
    const where = { ...doc, position: position(text, at) }
    await s.send('textDocument/completion', where)
    await s.send('textDocument/signatureHelp', where)
  }
  // Rename: to a new name, to a name the text has already, and to names
  // that are refused
  const picked = spread(names, full ? 40 : 6)
  for (const [i, { at, name }] of picked.entries()) {
    const type = /^[A-Z]/.test(name)
    const other = names[(i * 7919) % names.length].name
    const newName = [`${name}2`, other, 'if', 'u32', 'sqrt', name, type ? 'Zed' : 'zed', type ? 'zed' : 'Zed', `${name}-`, `${name}_x-y`][i % 10]
    await s.send('textDocument/rename', { ...doc, position: position(text, at), newName })
  }
}

// An incremental change of a document: the text from `start` to `end` replaced
function change(uri: string, version: number, text: string, start: number, end: number, written: string) {
  return {
    params: { textDocument: { uri, version }, contentChanges: [{ range: { start: position(text, start), end: position(text, end) }, text: written }] },
    text: text.slice(0, start) + written + text.slice(end),
  }
}

async function session(name: string, uri: string, text: string, files: Parameters<typeof serve>[0], root: string, imported: { uri: string; text: string }[]): Promise<Line[]> {
  const s = serve(files)
  let version = 1
  const edit = async (target: { uri: string; text: string }, start: number, end: number, written: string) => {
    const made = change(target.uri, ++version, target.text, start, end, written)
    target.text = made.text
    await s.send('textDocument/didChange', made.params, false)
  }
  await s.send('initialize', { processId: null, rootUri: root, capabilities: name.length % 2 === 0 ? { workspace: { workspaceEdit: { documentChanges: true } } } : {} })
  await s.send('initialized', {}, false)
  const doc = { uri, text }
  await s.send('textDocument/didOpen', { textDocument: { uri, languageId: 'encantis', version, text } }, false)
  await ask(s, uri, doc.text, true)

  // A line deleted, in the middle
  const lines = doc.text.split('\n')
  const lineStart = (n: number) => lines.slice(0, n).reduce((sum, l) => sum + l.length + 1, 0)
  const middle = Math.floor(lines.length / 2)
  const removed = doc.text.slice(lineStart(middle), Math.min(doc.text.length, lineStart(middle + 1)))
  await edit(doc, lineStart(middle), lineStart(middle) + removed.length, '')
  await ask(s, uri, doc.text, false)
  await edit(doc, lineStart(middle), lineStart(middle), removed)

  // A syntax error written, at the end of a line a third of the way down,
  // then at the start of the last declaration; and taken out again
  const third = Math.max(0, lineStart(Math.floor(lines.length / 3) + 1) - 1)
  await edit(doc, third, third, ' ( let = ')
  await ask(s, uri, doc.text, false)
  await edit(doc, third, third + ' ( let = '.length, '')
  const lastDecl = doc.text.lastIndexOf('\nfunc ')
  if (lastDecl >= 0) {
    await edit(doc, lastDecl + 1, lastDecl + 1, 'fu"nc ')
    await ask(s, uri, doc.text, false)
    await edit(doc, lastDecl + 1, lastDecl + 1 + 'fu"nc '.length, '')
  }
  await s.send('textDocument/hover', { textDocument: { uri }, position: position(doc.text, third) })

  // A name renamed by an edit of the text: the whole text sent anew
  const declared = /(?:^|\n)(?:export\s+)?func\s+([a-z][A-Za-z0-9_-]*)/.exec(doc.text)?.[1]
  if (declared) {
    const renamed = doc.text.replace(new RegExp(`(?<![A-Za-z0-9_-])${declared}(?![A-Za-z0-9_-])`, 'g'), `${declared}_renamed`)
    await s.send('textDocument/didChange', { textDocument: { uri, version: ++version }, contentChanges: [{ text: renamed }] }, false)
    await ask(s, uri, renamed, false)
    await s.send('textDocument/didChange', { textDocument: { uri, version: ++version }, contentChanges: [{ text: doc.text }] }, false)
  }

  // What it imports, open and edited while this document is open
  for (const other of imported.slice(0, 2)) {
    await s.send('textDocument/didOpen', { textDocument: { uri: other.uri, languageId: 'encantis', version: ++version, text: other.text } }, false)
    await s.send('textDocument/documentSymbol', { textDocument: { uri: other.uri } })
    const exported = /export\s+func\s+([a-z][A-Za-z0-9_-]*)/.exec(other.text)
    if (exported) {
      // An exported function of it renamed by an edit, which breaks the importer
      const at = (exported.index as number) + exported[0].length
      await edit(other, at, at, '_gone')
      await ask(s, uri, doc.text, false)
      await ask(s, other.uri, other.text, false)
      await edit(other, at, at + '_gone'.length, '')
    }
    // A syntax error in it
    await edit(other, other.text.length, other.text.length, '\nfunc (')
    await ask(s, uri, doc.text, false)
    await edit(other, other.text.length - '\nfunc ('.length, other.text.length, '')
    await s.send('textDocument/didClose', { textDocument: { uri: other.uri } }, false)
    await s.send('textDocument/hover', { textDocument: { uri }, position: position(doc.text, identifiers(doc.text)[3]?.at ?? 0) })
  }

  await s.send('textDocument/didClose', { textDocument: { uri } }, false)
  await s.send('textDocument/hover', { textDocument: { uri }, position: { line: 0, character: 0 } })
  await s.send('shutdown')
  return [{ session: name, kind: 'driver', web: files.web !== undefined }, ...s.lines]
}

// --- The files ---

function sourcesUnder(dir: string): string[] {
  const found: string[] = []
  for (const entry of readdirSync(dir).sort()) {
    const path = join(dir, entry)
    if (statSync(path).isDirectory()) found.push(...sourcesUnder(path))
    else if (entry.endsWith('.ents')) found.push(path)
  }
  return found
}

const read = (path: string): string | null => {
  try {
    return readFileSync(path, 'utf8')
  } catch {
    return null
  }
}

// The source files a text imports, as the loader resolves them
function importsOf(path: string, text: string): string[] {
  return [...text.matchAll(/import\s+"(\.{1,2}\/[^"]+)"/g)].map((m) => {
    const target = resolve(dirname(path), m[1])
    return target.endsWith('.ents') ? target : `${target}.ents`
  })
}

rmSync(outDir, { recursive: true, force: true })
mkdirSync(outDir, { recursive: true })
const files = ['examples', 'lib', 'packages/compiler/tests/fixtures'].flatMap((dir) => sourcesUnder(join(repo, dir)))
let sessions = 0
let messages = 0
const keep = (name: string, lines: Line[]) => {
  const text = lines.map((line) => JSON.stringify(line)).join('\n')
  writeFileSync(join(outDir, `${name.replace(/[^A-Za-z0-9_.-]/g, '_')}.jsonl.gz`), Bun.gzipSync(Buffer.from(`${text}\n`)))
  sessions++
  messages += lines.length
}
for (const path of files) {
  const name = relative(repo, path)
  if (only && !name.includes(only)) continue
  const text = readFileSync(path, 'utf8')
  const uri = pathToFileURL(path).href
  // The workspace's files, as the editor finds them: those beside the file
  const found = sourcesUnder(dirname(path)).slice(0, 12).map((p) => pathToFileURL(p).href)
  const imported = importsOf(path, text).filter((p) => read(p) !== null).map((p) => ({ uri: pathToFileURL(p).href, text: read(p) as string }))
  const started = performance.now()
  keep(name, await session(name, uri, text, { read, found }, pathToFileURL(dirname(path)).href, imported))
  console.error(`${name}: ${Math.round(performance.now() - started)} ms`)
}

// A web editor's files: the client has them
for (const path of files.filter((p) => p.includes('/examples/modular/') || p.includes('/fixtures/modular/'))) {
  const name = `web/${relative(repo, path)}`
  if (only && !name.includes(only)) continue
  const web = new Map<string, string>()
  const vfs = (p: string) => `vscode-vfs://github/creationix/encantis/${relative(repo, p).split('/').map(encodeURIComponent).join('/')}`
  for (const file of sourcesUnder(dirname(path))) web.set(vfs(file), readFileSync(file, 'utf8'))
  const text = readFileSync(path, 'utf8')
  const imported = importsOf(path, text).filter((p) => web.has(vfs(p))).map((p) => ({ uri: vfs(p), text: web.get(vfs(p)) as string }))
  keep(name, await session(name, vfs(path), text, { read: () => null, found: [...web.keys()], web }, vfs(dirname(path)), imported))
  console.error(name)
}
console.error(`${sessions} sessions, ${messages} lines in ${relative(repo, outDir)}`)
process.exit(0)
