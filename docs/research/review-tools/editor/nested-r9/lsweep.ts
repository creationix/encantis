// LSP sweep: bun lsweep.ts <worktree> <out> <files...>  (RENAME=1 for rename edits)
// per identifier: hover, definition, references, highlight, [rename]; completion after each '.'
// per file: diagnostics, symbols (outline), inlay hints, semantic tokens
import { readFileSync, writeFileSync } from 'node:fs'
const [wt, out, ...files] = process.argv.slice(2)
const { startServer } = await import(`${wt}/packages/lsp/src/serve.ts`)
type Handler = (params: unknown) => unknown
const handlers = new Map<string, Handler>()
const sent = new Map<string, unknown>()
const connection = new Proxy({}, {
  get(_t, name: string) {
    if (name === 'languages') return {
      semanticTokens: { on: (h: Handler) => handlers.set('semanticTokens', h) },
      inlayHint: { on: (h: Handler) => handlers.set('inlayHint', h) },
    }
    if (name === 'sendDiagnostics') return (d: any) => sent.set(d.uri, d.diagnostics)
    if (name === 'listen') return () => {}
    if (name === 'console') return { log() {}, error() {}, warn() {}, info() {} }
    return (handler: Handler) => { handlers.set(name, handler); return { dispose() {} } }
  },
}) as any
startServer(connection, { readFile: async (p: string) => { try { return readFileSync(p, 'utf8') } catch { return null } } })
handlers.get('onInitialize')?.({ capabilities: {}, rootUri: null, workspaceFolders: null })
const lines: string[] = []
const loc = (r: any) => r ? `${r.range.start.line + 1}:${r.range.start.character + 1}` : null
for (const file of files) {
  let text: string
  try { text = readFileSync(file, 'utf8') } catch { continue }
  const uri = `file://${file}`
  sent.delete(uri)
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
  for (let i = 0; i < 1000 && !sent.has(uri); i++) await Bun.sleep(2)
  lines.push(`${file} DIAGS ${JSON.stringify(((sent.get(uri) as any[]) ?? []).map((x: any) => `${x.range.start.line + 1}:${x.range.start.character + 1} ${x.message}`))}`)
  const posOf = (offset: number) => { const before = text.slice(0, offset); return { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 } }
  const masked = text.replace(/\/\/[^\n]*/g, (s) => ' '.repeat(s.length))
  const re = /[A-Za-z_][A-Za-z0-9_-]*/g
  let m: RegExpExecArray | null
  const safe = async (f: () => unknown) => { try { return await f() } catch (e: any) { return `THROW ${String(e?.message ?? e).slice(0, 160)}` } }
  while ((m = re.exec(masked))) {
    const p = posOf(m.index)
    const td = { textDocument: { uri }, position: p }
    const h: any = await safe(() => handlers.get('onHover')?.(td))
    const d: any = await safe(() => handlers.get('onDefinition')?.(td))
    const r: any = await safe(() => handlers.get('onReferences')?.({ ...td, context: { includeDeclaration: true } }))
    const hl: any = await safe(() => handlers.get('onDocumentHighlight')?.(td))
    const rn: any = process.env.RENAME ? await safe(() => handlers.get('onRenameRequest')?.({ ...td, newName: 'zzq' })) : '-'
    const hv = h && typeof h === 'object' ? JSON.stringify(h.contents.value) : String(h)
    const dv = d && typeof d === 'object' ? (Array.isArray(d) ? d.map(loc).join(',') : loc(d) + (d.uri !== uri ? ` ${d.uri.replace(/^.*\//, '')}` : '')) : String(d)
    const rv = Array.isArray(r) ? r.map((x: any) => loc(x) + (x.uri !== uri ? `@${x.uri.replace(/^.*\//, '')}` : '')).join(',') : String(r)
    const hlv = Array.isArray(hl) ? hl.map((x: any) => `${loc(x)}${x.kind ? `k${x.kind}` : ''}`).join(',') : String(hl)
    const edits = rn && typeof rn === 'object' ? (rn.changes?.[uri] ?? rn.documentChanges?.[0]?.edits ?? []).map(loc).join(',') + (rn.changes ? ` files=${Object.keys(rn.changes).length}` : '') : String(rn)
    lines.push(`${file}:${p.line + 1}:${p.character + 1} ${m[0]} H=${hv} D=${dv} R=${rv} HL=${hlv} RN=${edits}`)
  }
  // completion right after each '.' and at the end of each word that follows one
  const dot = /\.([A-Za-z_][A-Za-z0-9_-]*)?/g
  while ((m = dot.exec(masked))) {
    const p = posOf(m.index + 1)
    const c: any = await safe(() => handlers.get('onCompletion')?.({ textDocument: { uri }, position: p }))
    const items = Array.isArray(c) ? c : c?.items
    lines.push(`${file}:${p.line + 1}:${p.character + 1} COMPL ${Array.isArray(items) ? JSON.stringify(items.map((i: any) => `${i.label}|${i.kind}|${i.detail ?? ''}`)) : String(c)}`)
  }
  const syms: any = await safe(() => handlers.get('onDocumentSymbol')?.({ textDocument: { uri } }))
  lines.push(`${file} SYMS ${JSON.stringify(syms)}`)
  const hints: any = await safe(() => handlers.get('inlayHint')?.({ textDocument: { uri }, range: { start: { line: 0, character: 0 }, end: { line: 1e6, character: 0 } } }))
  lines.push(`${file} HINTS ${JSON.stringify(Array.isArray(hints) ? hints.map((x: any) => `${x.position.line + 1}:${x.position.character + 1}${typeof x.label === 'string' ? x.label : JSON.stringify(x.label)}`) : hints)}`)
  const toks: any = await safe(() => handlers.get('semanticTokens')?.({ textDocument: { uri } }))
  lines.push(`${file} TOKENS ${JSON.stringify(toks?.data ?? toks)}`)
  handlers.get('onDidCloseTextDocument')?.({ textDocument: { uri } })
}
writeFileSync(out, lines.join('\n') + '\n')
