// How long a language server takes to report diagnostics after an edit: a
// server started as VS Code starts the desktop one (a process, on stdin and
// stdout), a file opened, and then, a number of times, a character typed at
// the end of a line in the middle of the file and taken out again.
//
//   node packages/extension/test/time.mjs <file.ents> [server.js] [edits]
//
// The server is dist/node/server.js by default (`bun run build:ext`), and
// 20 edits are timed.

import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const [file, script = join(here, '..', 'dist', 'node', 'server.js'), edits = '20'] = process.argv.slice(2);
if (!file) {
  console.error('usage: node packages/extension/test/time.mjs <file.ents> [server.js] [edits]');
  process.exit(2);
}

const started = performance.now();
const child = spawn(process.execPath, [resolve(script), '--stdio'], { stdio: ['pipe', 'pipe', 'inherit'] });
let pending = Buffer.alloc(0);
const waiting = [];
child.stdout.on('data', (chunk) => {
  pending = Buffer.concat([pending, chunk]);
  for (;;) {
    const head = pending.indexOf('\r\n\r\n');
    if (head < 0) return;
    const length = Number(/Content-Length: (\d+)/.exec(pending.subarray(0, head).toString())[1]);
    if (pending.length < head + 4 + length) return;
    const message = JSON.parse(pending.subarray(head + 4, head + 4 + length).toString());
    pending = pending.subarray(head + 4 + length);
    // The workspace's files, as the editor answers
    if (message.method === 'encantis/findFiles') write({ jsonrpc: '2.0', id: message.id, result: [uri] });
    else if (message.method !== undefined && message.id !== undefined) write({ jsonrpc: '2.0', id: message.id, result: null });
    for (const [i, wait] of waiting.entries()) {
      if (wait.when(message)) {
        waiting.splice(i, 1);
        wait.done(message);
        break;
      }
    }
  }
});
function write(message) {
  const text = JSON.stringify(message);
  child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
}
const until = (when) => new Promise((done) => waiting.push({ when, done }));
const diagnostics = () => until((m) => m.method === 'textDocument/publishDiagnostics' && m.params.uri === uri);

const path = resolve(file);
const uri = pathToFileURL(path).href;
const text = readFileSync(path, 'utf8');
const lines = text.split('\n');
const line = Math.floor(lines.length / 2);
const end = { line, character: lines[line].length };

write({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { processId: process.pid, rootUri: pathToFileURL(dirname(path)).href, capabilities: {} } });
await until((m) => m.id === 1);
write({ jsonrpc: '2.0', method: 'initialized', params: {} });
const ready = performance.now();
write({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { uri, languageId: 'encantis', version: 1, text } } });
const first = await diagnostics();
const opened = performance.now();

const times = [];
let version = 1;
for (let i = 0; i < Number(edits); i++) {
  for (const change of [{ range: { start: end, end }, text: ' ' }, { range: { start: end, end: { line, character: end.character + 1 } }, text: '' }]) {
    const sent = performance.now();
    write({ jsonrpc: '2.0', method: 'textDocument/didChange', params: { textDocument: { uri, version: ++version }, contentChanges: [change] } });
    await diagnostics();
    times.push(performance.now() - sent);
  }
}
write({ jsonrpc: '2.0', id: 2, method: 'shutdown' });
await until((m) => m.id === 2);
write({ jsonrpc: '2.0', method: 'exit' });

times.sort((a, b) => a - b);
const ms = (n) => `${n.toFixed(1)} ms`;
console.log(`${script}`);
console.log(`  ${file}: ${lines.length} lines, ${first.params.diagnostics.length} diagnostics`);
console.log(`  started and initialized in ${ms(ready - started)}; diagnostics ${ms(opened - ready)} after it is opened`);
console.log(`  diagnostics after an edit, of ${times.length}: median ${ms(times[times.length >> 1])}, fastest ${ms(times[0])}, slowest ${ms(times[times.length - 1])}`);
