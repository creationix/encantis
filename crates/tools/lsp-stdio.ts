// The language server end to end, over stdin and stdout: gives the Rust
// command and the TypeScript one (`bun packages/cli/src/cli.ts lsp`) the
// same framed messages and compares the framed messages each writes.
//
//   cargo build --release -p encantis-lsp --example lsp_stdio
//   bun crates/tools/lsp-stdio.ts [--rust "<command>"] [--most <n>] [session.jsonl.gz ...]
//
// The messages are those of the sessions `lsp-oracle.ts` wrote for files on
// disk (target/oracle/lsp/driver, not the web ones): both servers read the
// same files. `--most`: only that many sessions, the smallest (default 12).
// `--rust`: the Rust command (default target/release/examples/lsp_stdio).
//
// A message is sent when the one before is answered: a request when its
// answer is in, a notification when its document's diagnostics are and nothing
// more has been written for a while
// (the TypeScript server reads the disk between the two). What is compared
// for each message is the answer by its id and the notifications for each
// document, in order; a semantic tokens' resultId, which is the time, is not.
// Each server must also end with code 0 once `exit` follows `shutdown`.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'

const repo = resolve(import.meta.dir, '../..')
const args = process.argv.slice(2)
const option = (name: string) => {
  const at = args.indexOf(name)
  return at >= 0 ? args.splice(at, 2)[1] : undefined
}
const rust = (option('--rust') ?? join(repo, 'target/release/examples/lsp_stdio')).split(' ')
const most = Number(option('--most') ?? 12)
const typescript = ['bun', join(repo, 'packages/cli/src/cli.ts'), 'lsp']

type Message = { id?: number | string; method?: string; params?: { uri?: string }; result?: unknown; error?: unknown }

function sessionsIn(paths: string[]): string[] {
  const found: string[] = []
  for (const path of paths) {
    if (statSync(path).isDirectory()) found.push(...sessionsIn(readdirSync(path).sort().map((entry) => join(path, entry))))
    else if (path.endsWith('.jsonl.gz')) found.push(path)
  }
  return found
}

// The messages a session's client sent that are no answers
function scripted(path: string): Message[] | null {
  const lines = new TextDecoder().decode(Bun.gunzipSync(readFileSync(path))).split('\n').filter((line) => line)
  if (JSON.parse(lines[0]).web) return null
  return lines.map((line) => JSON.parse(line).in as Message | undefined).filter((m): m is Message => m?.method !== undefined)
}

// What a server writes for each message it is given
async function run(command: string[], messages: Message[]): Promise<{ steps: Message[][]; code: number }> {
  const child = Bun.spawn(command, { stdin: 'pipe', stdout: 'pipe', stderr: 'ignore' })
  const steps: Message[][] = []
  let current: Message[] = []
  let last = performance.now()
  let wake = () => {}
  ;(async () => {
    let buffer = Buffer.alloc(0)
    for await (const chunk of child.stdout) {
      buffer = Buffer.concat([buffer, chunk])
      for (;;) {
        const head = buffer.indexOf('\r\n\r\n')
        if (head < 0) break
        const length = Number(/Content-Length: (\d+)/i.exec(buffer.subarray(0, head).toString())?.[1])
        if (buffer.length < head + 4 + length) break
        current.push(JSON.parse(buffer.subarray(head + 4, head + 4 + length).toString()))
        buffer = buffer.subarray(head + 4 + length)
        last = performance.now()
        wake()
      }
    }
  })()
  for (const message of messages) {
    current = []
    steps.push(current)
    const text = JSON.stringify(message)
    child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`)
    child.stdin.flush()
    last = performance.now()
    if (message.id !== undefined) {
      while (!current.some((m) => m.method === undefined && m.id === message.id)) await new Promise<void>((done) => { wake = done })
    } else {
      // A document opened, changed or closed is checked, which says so with
      // its diagnostics; the documents that import it are checked after it
      const uri = (message.params as { textDocument?: { uri?: string } } | undefined)?.textDocument?.uri
      const started = performance.now()
      const checked = () => uri === undefined || current.some((m) => m.method === 'textDocument/publishDiagnostics' && m.params?.uri === uri)
      while (!checked() && performance.now() - started < 20000) await Bun.sleep(10)
      while (performance.now() - last < 300) await Bun.sleep(25)
    }
  }
  const exit = JSON.stringify({ jsonrpc: '2.0', method: 'exit' })
  child.stdin.write(`Content-Length: ${exit.length}\r\n\r\n${exit}`)
  child.stdin.flush()
  return { steps, code: await child.exited }
}

function sent(messages: Message[]): Map<string, string> {
  const byKey = new Map<string, string[]>()
  for (const message of messages) {
    const key = message.method === undefined ? `answer ${message.id}` : `${message.method} ${message.params?.uri ?? ''}`
    const result = message.result as { resultId?: string } | null
    if (result && typeof result === 'object' && 'resultId' in result) delete result.resultId
    byKey.set(key, [...(byKey.get(key) ?? []), JSON.stringify(message)])
  }
  return new Map([...byKey].map(([key, list]) => [key, list.join('\n')]))
}

const paths = sessionsIn(args.length > 0 ? args : [join(repo, 'target/oracle/lsp/driver')])
const sessions = paths
  .map((path) => ({ path, messages: scripted(path) }))
  .filter((s): s is { path: string; messages: Message[] } => s.messages !== null)
  .sort((a, b) => a.messages.length - b.messages.length)
  .slice(0, most)
const tallies = new Map<string, { compared: number; same: number }>()
let shown = 0
for (const { path, messages } of sessions) {
  const [theirs, ours] = await Promise.all([run(typescript, messages), run(rust, messages)])
  const count = (feature: string, same: boolean, describe: () => string) => {
    const tally = tallies.get(feature) ?? { compared: 0, same: 0 }
    tallies.set(feature, tally)
    tally.compared++
    if (same) tally.same++
    else if (shown++ < 10) console.log(describe())
  }
  count('(exit code)', theirs.code === ours.code && ours.code === 0, () => `${path}: exit codes ${theirs.code} (ts), ${ours.code} (rust)`)
  messages.forEach((message, i) => {
    const [a, b] = [sent(theirs.steps[i]), sent(ours.steps[i])]
    for (const key of new Set([...a.keys(), ...b.keys()])) {
      const feature = key.startsWith('answer ') ? (message.method as string) : key.split(' ')[0]
      count(feature, a.get(key) === b.get(key), () => `${path} step ${i} ${key}\n  in:   ${JSON.stringify(message).slice(0, 300)}\n  ts:   ${a.get(key)?.slice(0, 800)}\n  rust: ${b.get(key)?.slice(0, 800)}\n`)
    }
  })
  console.error(`${path}: ${messages.length} messages`)
}
let [compared, same] = [0, 0]
for (const [feature, tally] of [...tallies].sort()) {
  console.log(`${feature}: ${tally.same} of ${tally.compared} identical`)
  compared += tally.compared
  same += tally.same
}
console.log(`in all: ${same} of ${compared} identical, in ${sessions.length} sessions`)
process.exit(same === compared ? 0 : 1)
