// Drives the language server of the worktree named in argv[2] through a fake connection.
import type { Connection, Hover, MarkupContent } from 'vscode-languageserver/lib/common/api'
type Handler = (params: unknown) => unknown
const tree = process.argv[2]
const { startServer } = await import(`${tree}/packages/extension/src/server/serve.ts`)
export function server(text: string, uri = 'file:///probe.ents') {
  const handlers = new Map<string, Handler>()
  const connection = new Proxy({}, {
    get(_t, name: string) {
      if (name === 'languages') return { semanticTokens: { on: () => {} } }
      if (name === 'sendDiagnostics' || name === 'listen') return () => {}
      return (h: Handler) => { handlers.set(name, h); return { dispose() {} } }
    },
  }) as Connection
  startServer(connection)
  let current = text
  let version = 1
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version, text } })
  const pos = (offset: number) => {
    const before = current.slice(0, offset)
    return { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
  }
  const loc = (l: any) => (l ? `${l.range.start.line}:${l.range.start.character}` : null)
  return {
    change(next: string) { current = next; version++; handlers.get('onDidChangeTextDocument')?.({ textDocument: { uri, version }, contentChanges: [{ text: next }] }) },
    hover(offset: number): string | null {
      const h = handlers.get('onHover')?.({ textDocument: { uri }, position: pos(offset) }) as Hover | null
      return h ? (h.contents as MarkupContent).value.replace(/```encantis\n|\n```/g, '').replace(/\n/g, ' | ') : null
    },
    def(offset: number) { return loc(handlers.get('onDefinition')?.({ textDocument: { uri }, position: pos(offset) })) },
    refs(offset: number) {
      const r = handlers.get('onReferences')?.({ textDocument: { uri }, position: pos(offset), context: { includeDeclaration: true } }) as any[] | null
      return r ? r.map(loc).join(',') : null
    },
  }
}
