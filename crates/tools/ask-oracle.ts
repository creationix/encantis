// What the released language server answers about places in a text, for the
// Rust one to be compared with: the documents come on standard input, a JSON
// object a line with its `uri`, its `text` and its `asks`, each a `method`
// and what is asked beside the document, and go out the same way with the
// `answers`, each a `result` or the message of an `error`.
//
//   spec --ask-cases | bun crates/tools/ask-oracle.ts > answers.jsonl
//   spec --ask answers.jsonl

import { readFile } from 'node:fs/promises'
import type { Connection } from 'vscode-languageserver/lib/common/api'
import { startServer } from '../../packages/lsp/src/serve'

type Handler = (params: unknown) => unknown
type Ask = { method: string; params: object }

// The requests, by the methods they come with
const names: Record<string, string> = {
  codeAction: 'onCodeAction',
  completion: 'onCompletion',
  definition: 'onDefinition',
  documentHighlight: 'onDocumentHighlight',
  hover: 'onHover',
  incomingCalls: 'callHierarchy.onIncomingCalls',
  inlayHint: 'inlayHint.on',
  outgoingCalls: 'callHierarchy.onOutgoingCalls',
  prepareCallHierarchy: 'callHierarchy.onPrepare',
  prepareRename: 'onPrepareRename',
  references: 'onReferences',
  rename: 'onRenameRequest',
  signatureHelp: 'onSignatureHelp',
}
const handlers = new Map<string, Handler>()
const on = (name: string) => (handler: Handler) => {
  handlers.set(name, handler)
  return { dispose() {} }
}
const connection = new Proxy({}, {
  get(_target, name: string) {
    if (name === 'languages') return new Proxy({}, { get: (_t, language: string) => new Proxy({}, { get: (_u, event: string) => on(`${language}.${event}`) }) })
    if (name === 'listen' || name === 'sendDiagnostics') return () => {}
    return on(name)
  },
}) as Connection
startServer(connection, { readFile: (path) => readFile(path, 'utf8').catch(() => null) })

const say = (row: object) => console.log(JSON.stringify(row, (_key, value) => (typeof value === 'string' ? value.toWellFormed() : value)))

const rows = (await Bun.stdin.text()).split('\n').filter(Boolean)
for (const row of rows) {
  const document = JSON.parse(row) as { uri: string; text: string; asks: Ask[] }
  const textDocument = { uri: document.uri }
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { ...textDocument, languageId: 'encantis', version: 0, text: document.text } })
  const answers: object[] = []
  for (const { method, params } of document.asks) {
    try {
      answers.push({ result: (await handlers.get(names[method])?.({ textDocument, ...params })) ?? null })
    } catch (e) {
      answers.push({ error: (e as Error).message })
    }
  }
  say({ ...document, answers })
  handlers.get('onDidCloseTextDocument')?.({ textDocument })
}
