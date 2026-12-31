// What the released language server answers, for the Rust one to be compared
// with: the documents come on standard input, a JSON object a line with its
// `uri` and its `steps`, each the `changes` an editor sends (the first of all
// of the text), and go out the same way with the `answers` after each step.
//
//   spec --lsp-cases | bun crates/tools/lsp-oracle.ts > answers.jsonl
//   spec --lsp answers.jsonl

import { readFile } from 'node:fs/promises'
import type { Connection } from 'vscode-languageserver/lib/common/api'
import { startServer } from '../../packages/lsp/src/serve'

type Handler = (params: unknown) => unknown
type Step = { changes: { text: string }[]; text: string }

// A connection that keeps the handlers the server registers, and the last
// diagnostics it sends of each document
const handlers = new Map<string, Handler>()
const sent = new Map<string, unknown[]>()
const on = (name: string) => (handler: Handler) => {
  handlers.set(name, handler)
  return { dispose() {} }
}
const connection = new Proxy({}, {
  get(_target, name: string) {
    if (name === 'languages') return new Proxy({}, { get: (_t, language: string) => new Proxy({}, { get: (_u, event: string) => on(`${language}.${event}`) }) })
    if (name === 'listen') return () => {}
    if (name === 'sendDiagnostics') return (p: { uri: string; diagnostics: unknown[] }) => sent.set(p.uri, p.diagnostics)
    return on(name)
  },
}) as Connection
startServer(connection, { readFile: (path) => readFile(path, 'utf8').catch(() => null) })

// (a message that quotes one unit of a character has half of it)
const say = (row: object) => console.log(JSON.stringify(row, (_key, value) => (typeof value === 'string' ? value.toWellFormed() : value)))

const rows = (await Bun.stdin.text()).split('\n').filter(Boolean)
for (const row of rows) {
  const document = JSON.parse(row) as { uri: string; steps: Step[] }
  const textDocument = { uri: document.uri }
  const ask = async (name: string) => handlers.get(name)?.({ textDocument })
  const answers: unknown[] = []
  try {
    for (const [version, { changes }] of document.steps.entries()) {
      if (version === 0) handlers.get('onDidOpenTextDocument')?.({ textDocument: { ...textDocument, languageId: 'encantis', version, text: changes[0].text } })
      else handlers.get('onDidChangeTextDocument')?.({ textDocument: { ...textDocument, version }, contentChanges: changes })
      // (a request waits for the check, so the diagnostics are there after it)
      const symbols = await ask('onDocumentSymbol')
      const tokens = await ask('semanticTokens.on')
      answers.push({ diagnostics: sent.get(document.uri), symbols, tokens, links: await ask('onDocumentLinks'), formatting: await ask('onDocumentFormatting') })
    }
    say({ ...document, answers })
  } catch (e) {
    say({ ...document, threw: String((e as Error).message).split('\n')[0] })
  }
  handlers.get('onDidCloseTextDocument')?.({ textDocument })
}
