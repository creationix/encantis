// Keeps what the TypeScript language server's own tests ask of it and what
// it answers, each server a test starts as a session of
// target/oracle/lsp/tests, for the Rust server to be asked the same
// (`cargo run --release -p encantis-lsp --example lsp_replay`).
//
//   bun test --preload ./crates/tools/lsp-record.ts packages/lsp/src/serve.test.ts packages/lsp/src/editing.test.ts
//
// The tests call the handlers the server registers on a connection of their
// own making, so what is kept is at that level, written as the JSON-RPC
// messages it stands for (see lsp-oracle.ts for the lines): a handler called
// is a request or a notification `in`, what it returns or throws the answer
// `out`, `sendDiagnostics` a notification `out`, and a call of an option the
// test gave (readFile, readUri, findFiles) a `host` line. A handler's answer
// is written when it is there, which for one that awaits is after the lines
// of what the test did meanwhile.
import { mock } from 'bun:test'
import { appendFileSync, mkdirSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import * as real from '../../packages/lsp/src/serve'

const out = resolve(import.meta.dir, '../../target/oracle/lsp/tests')
rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })

const METHODS: Record<string, string> = {
  onInitialize: 'initialize',
  onHover: 'textDocument/hover',
  onDefinition: 'textDocument/definition',
  onReferences: 'textDocument/references',
  onDocumentHighlight: 'textDocument/documentHighlight',
  onDocumentSymbol: 'textDocument/documentSymbol',
  onWorkspaceSymbol: 'workspace/symbol',
  onCompletion: 'textDocument/completion',
  onSignatureHelp: 'textDocument/signatureHelp',
  onPrepareRename: 'textDocument/prepareRename',
  onRenameRequest: 'textDocument/rename',
  onDocumentLinks: 'textDocument/documentLink',
  onDocumentFormatting: 'textDocument/formatting',
  onWillSaveTextDocumentWaitUntil: 'textDocument/willSaveWaitUntil',
}
const NOTIFICATIONS: Record<string, string> = {
  onDidOpenTextDocument: 'textDocument/didOpen',
  onDidChangeTextDocument: 'textDocument/didChange',
  onDidCloseTextDocument: 'textDocument/didClose',
}

type Handler = (...args: unknown[]) => unknown
const thenable = (value: unknown): value is Promise<unknown> => typeof (value as { then?: unknown })?.then === 'function'

// Taken before the module is replaced: afterwards `real.startServer` is the one below
const original = { ...real }
let sessions = 0
const startServer: typeof real.startServer = (connection, options = {}) => {
  const file = join(out, `${String(++sessions).padStart(3, '0')}.jsonl`)
  // Written at once, as it is then: what a test holds it may change later
  const line = (record: unknown) => appendFileSync(file, `${JSON.stringify(record)}\n`)
  line({ session: `tests/${sessions}`, kind: 'tests', options: Object.keys(options) })
  let nextId = 1

  const wrap = (method: string, request: boolean, handler: Handler): Handler => (...args) => {
    const id = request ? nextId++ : undefined
    line({ in: { jsonrpc: '2.0', ...(id !== undefined ? { id } : {}), method, params: args[0] } })
    const answer = (result: unknown) => id !== undefined && line({ out: { jsonrpc: '2.0', id, result: result ?? null } })
    const refuse = (e: unknown) => {
      const error = e as { code?: unknown; message?: string }
      if (id === undefined) line({ out: { jsonrpc: '2.0', method: 'window/logMessage', params: { type: 1, message: `Notification handler '${method}' failed with message: ${error?.message}` } } })
      else line({ out: { jsonrpc: '2.0', id, error: typeof error?.code === 'number' ? { code: error.code, message: error.message } : { code: -32603, message: `Request ${method} failed with message: ${error?.message}` } } })
    }
    try {
      const result = handler(...args)
      if (thenable(result)) result.then(answer, refuse)
      else answer(result)
      return result
    } catch (e) {
      refuse(e)
      throw e
    }
  }

  const given: Record<string, Handler> = {}
  for (const [name, option] of Object.entries(options) as [string, Handler][]) {
    given[name] = (...args) => {
      const said = (result: unknown) => line({ host: name, arg: args[0], result: result ?? null })
      const threw = (e: unknown) => line({ host: name, arg: args[0], error: String((e as Error)?.message ?? e) })
      try {
        const result = option(...args)
        if (thenable(result)) result.then(said, threw)
        else said(result)
        return result
      } catch (e) {
        threw(e)
        throw e
      }
    }
  }

  const recording = new Proxy(connection, {
    get(target, name: string) {
      const value = (target as unknown as Record<string, unknown>)[name]
      if (name === 'sendDiagnostics') {
        return (params: unknown) => {
          line({ out: { jsonrpc: '2.0', method: 'textDocument/publishDiagnostics', params } })
          return (value as Handler)(params)
        }
      }
      if (name === 'languages') {
        const languages = value as { semanticTokens: { on: Handler }; inlayHint: { on: Handler } }
        return {
          semanticTokens: { on: (handler: Handler) => languages.semanticTokens.on(wrap('textDocument/semanticTokens/full', true, handler)) },
          inlayHint: { on: (handler: Handler) => languages.inlayHint.on(wrap('textDocument/inlayHint', true, handler)) },
        }
      }
      if (METHODS[name]) return (handler: Handler) => (value as Handler)(wrap(METHODS[name], true, handler))
      if (NOTIFICATIONS[name]) return (handler: Handler) => (value as Handler)(wrap(NOTIFICATIONS[name], false, handler))
      return value
    },
  })
  return original.startServer(recording, given as real.ServerOptions)
}
mock.module(resolve(import.meta.dir, '../../packages/lsp/src/serve.ts'), () => ({ ...original, startServer }))
