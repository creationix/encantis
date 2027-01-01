// The worker beside `ents lsp`: the same messages to both, and the same
// answers. The worker is `worker.js` in a thread of node, with some half of
// the stack a worker has in Chrome.
//
//   spec --lsp-cases > documents.jsonl
//   node crates/web/test.mjs encantis_web.wasm ents documents.jsonl [1/6]
//
// With `1/6` only the first of every six documents, so that six of these can
// run at once.

import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'
import { Worker } from 'node:worker_threads'
import { brotliCompressSync } from 'node:zlib'

const [module, ents, documents, share = '1/1'] = process.argv.slice(2)
const [part, parts] = share.split('/').map(Number)
const once = { skip: part > 1 }
const root = join(import.meta.dirname, '../..')
const text = (path) => readFileSync(join(root, path), 'utf8')

// A server as its client has it: what is sent to it, and what comes, in order.
// It ends with its test, also where that fails.
class Client {
  #came = []
  #waits = []
  constructor(t) {
    t.after(() => this.end())
  }
  came(message) {
    const wait = this.#waits.shift()
    wait ? wait(message) : this.#came.push(message)
  }
  next() {
    return this.#came.length ? Promise.resolve(this.#came.shift()) : new Promise((wait) => this.#waits.push(wait))
  }
  async initialize(folder) {
    const workspaceFolders = folder ? [{ uri: pathToFileURL(folder).href, name: 'w' }] : []
    this.send({ id: 0, method: 'initialize', params: { capabilities: {}, workspaceFolders } })
    return this.next()
  }
}

class Page extends Client {
  constructor(t) {
    super(t)
    const host = `const { parentPort } = require('node:worker_threads')
      globalThis.self = { postMessage: (message) => parentPort.postMessage(message), close: () => process.exit() }
      ${text('crates/web/worker.js')}
      parentPort.on('message', (data) => (data === 'memory' ? self.postMessage(wasm.memory.buffer.byteLength) : self.onmessage({ data })))`
    // (where a call fails the worker says so on stderr, which is not shown)
    this.worker = new Worker(host, { eval: true, stderr: true, resourceLimits: { stackSizeMb: 0.5 } })
    this.worker.on('message', (message) => this.came(message))
    this.worker.postMessage(readFileSync(module))
  }
  send(message) {
    this.worker.postMessage({ jsonrpc: '2.0', ...message })
  }
  memory() {
    this.worker.postMessage('memory')
    return this.next()
  }
  end() {
    return this.worker.terminate()
  }
}

class Pipe extends Client {
  constructor(t) {
    super(t)
    this.server = spawn(ents, ['lsp'], { stdio: ['pipe', 'pipe', 'inherit'] })
    let bytes = Buffer.alloc(0)
    this.server.stdout.on('data', (more) => {
      bytes = Buffer.concat([bytes, more])
      for (;;) {
        const head = bytes.indexOf('\r\n\r\n') + 4
        const end = head + Number(/\d+/.exec(bytes.subarray(0, head)))
        if (head < 4 || bytes.length < end) return
        this.came(JSON.parse(bytes.subarray(head, end)))
        bytes = bytes.subarray(end)
      }
    })
  }
  send(message) {
    const body = JSON.stringify({ jsonrpc: '2.0', ...message })
    this.server.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`)
  }
  end() {
    this.server.kill()
  }
}

const about = ['documentSymbol', 'semanticTokens/full', 'documentLink', 'foldingRange', 'formatting', 'nope']

// All a client is told of a document after a change to it: its diagnostics,
// and what each request about it answers
async function told(client, uri, version, contentChanges) {
  const opened = { uri, languageId: 'encantis', version, text: contentChanges[0].text }
  if (version === 0) client.send({ method: 'textDocument/didOpen', params: { textDocument: opened } })
  else client.send({ method: 'textDocument/didChange', params: { textDocument: { uri, version }, contentChanges } })
  const all = [await client.next()]
  for (const [id, method] of about.entries()) client.send({ id, method: `textDocument/${method}`, params: { textDocument: { uri } } })
  for (const _ of about) all.push(await client.next())
  return all
}

const failed = (answers) => answers[0].params.diagnostics.some(({ message }) => message.startsWith('the compiler failed on this text'))
const nested = (depth) => `func f(a: u32) -> u32 => a${' + a'.repeat(depth)}\n`

// The size when it was last looked at and a tenth more: past it, find out what
// grew before the number is raised (docs/design/rust-compiler.md, The web
// worker)
const BUDGET = 765

test('what a browser is sent is within its budget', once, () => {
  const files = [module, join(import.meta.dirname, 'worker.js')]
  const sent = files.reduce((sum, file) => sum + brotliCompressSync(readFileSync(file)).length, 0) / 1000
  console.log(`${sent.toFixed()} KB in brotli`)
  assert(sent <= BUDGET, `${sent.toFixed()} KB in brotli, and the budget is ${BUDGET} KB`)
})

test(`every document of the repository, opened and edited, has the same answers, part ${part} of ${parts}`, async (t) => {
  const all = readFileSync(documents, 'utf8').split('\n').filter(Boolean)
  const lines = all.filter((_, i) => i % parts === part - 1)
  let texts = 0
  // (a program at the language's limits leaves the memory long, and every call
  // after it copies that: so there is a new pair now and then)
  for (let from = 0; from < lines.length; from += 500) {
    const [page, pipe] = [new Page(t), new Pipe(t)]
    assert.deepEqual(await page.initialize(), await pipe.initialize())
    for (const line of lines.slice(from, from + 500)) {
      const { id, uri, steps } = JSON.parse(line)
      for (const [version, { changes }] of steps.entries()) {
        const [here, there] = await Promise.all([page, pipe].map((client) => told(client, uri, version, changes)))
        assert.deepEqual(here, there, `${id}, edit ${version}`)
        texts++
      }
      for (const client of [page, pipe]) client.send({ method: 'textDocument/didClose', params: { textDocument: { uri } } })
      assert.deepEqual(await page.next(), await pipe.next())
    }
    for (const client of [page, pipe]) client.send({ id: 1, method: 'shutdown' })
    assert.deepEqual(await page.next(), await pipe.next())
    for (const client of [page, pipe]) client.send({ method: 'exit' })
    await Promise.all([new Promise((done) => page.worker.on('exit', done)), new Promise((done) => pipe.server.on('exit', done))])
  }
  assert(texts > 10000 / parts, `only ${texts} texts`)
})

test('it asks for the files of the workspace, and finds what the pipe finds', once, async (t) => {
  const folder = join(root, 'examples')
  const files = readdirSync(folder, { recursive: true }).filter((name) => name.endsWith('.ents'))
  const answers = {
    'encantis/findFiles': () => files.map((name) => pathToFileURL(join(folder, name)).href),
    'encantis/readFile': ({ uri }) => ({ text: readFileSync(new URL(uri), 'utf8'), uri }),
  }
  const found = []
  for (const client of [new Page(t), new Pipe(t)]) {
    await client.initialize(folder)
    client.send({ id: 1, method: 'workspace/symbol', params: { query: 'add' } })
    let message = await client.next()
    for (; message.method; message = await client.next()) client.send({ id: message.id, result: answers[message.method](message.params) })
    found.push(message.result.map((symbol) => JSON.stringify(symbol)).sort())
  }
  assert(found[0].length > 20)
  assert.deepEqual(found[0], found[1])
})

test('a call that ends the module fails alone', once, async (t) => {
  const [page, pipe] = [new Page(t), new Pipe(t)]
  for (const client of [page, pipe]) {
    await client.initialize()
    await told(client, 'file:///other.ents', 0, [{ text: text('examples/calc/calc.ents') }])
    await told(client, 'file:///deep.ents', 0, [{ text: 'def a = 1\n' }])
  }
  const memory = async () => {
    for (let version = 0; version < 100; version++) {
      const answers = await told(page, 'file:///deep.ents', version + 1, [{ text: nested(1500 + version) }])
      assert(failed(answers))
      assert.equal(answers[1].error.code, -32603)
    }
    return page.memory()
  }
  assert.equal(await memory(), await memory())
  // All else is as it was: the other document, and this one's next text
  const line = { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } }
  for (const [uri, change] of [['file:///other.ents', { range: line, text: '\n' }], ['file:///deep.ents', { text: nested(9) }]]) {
    const [here, there] = await Promise.all([page, pipe].map((client) => told(client, uri, 200, [change])))
    assert.deepEqual(here, there)
  }
})

test('the memory does not grow with the edits', once, async (t) => {
  const page = new Page(t)
  await page.initialize()
  const largest = text('examples/browser/lantern.ents')
  const lines = largest.split('\n').length
  let version = 0
  await told(page, 'file:///a.ents', version++, [{ text: largest }])
  // Each types a line somewhere and takes it out again, and opens and closes
  // another document
  const typed = ['x\n', '// a comment\n', 'let a = "\n', 'func f() {\n']
  const edits = async (count) => {
    for (let i = 0; i < count; i++) {
      const start = { line: (i * 37) % lines, character: 0 }
      await told(page, 'file:///a.ents', version++, [{ range: { start, end: start }, text: typed[i % typed.length] }])
      await told(page, 'file:///a.ents', version++, [{ range: { start, end: { line: start.line + 1, character: 0 } }, text: '' }])
      await told(page, `file:///${i}.ents`, 0, [{ text: largest.slice(i) }])
      page.send({ method: 'textDocument/didClose', params: { textDocument: { uri: `file:///${i}.ents` } } })
      await page.next()
    }
    return page.memory()
  }
  const early = await edits(100)
  assert.equal(await edits(400), early)
  console.log(`${early / 1024} KB after ${version} edits of ${largest.length} characters`)
})
