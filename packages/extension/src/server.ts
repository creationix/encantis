// Encantis language server, entry point of VS Code's desktop extension: the
// Rust server (crates/encantis-lsp, as the WebAssembly module beside this
// bundle) on stdin and stdout. (An editor or an agent that starts it as a
// command runs `encantis lsp`.)
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { LanguageServer, loadWasm, type Message } from './wasm';

// dist/encantis.wasm, beside dist/node/server.js. (Not by __dirname: the
// bundler writes the directory of this source file in its place.)
loadWasm(readFileSync(join(dirname(process.argv[1]), '..', 'encantis.wasm')));

// The server names a file by the path of its URI: on Windows /c:/dir/a.ents.
const windows = process.platform === 'win32';
const diskPath = (path: string) => (windows && /^\/[A-Za-z]:\//.test(path) ? path.slice(1) : path);

// A document's imports are read from disk where they are not open. The
// workspace's files are found by the editor (encantis/findFiles).
const server = new LanguageServer((path) => {
  try {
    return readFileSync(diskPath(path), 'utf8');
  } catch {
    return null;
  }
});

function exit(code: number): void {
  // What is written is sent before the process ends.
  process.stdout.write('', () => process.exit(code));
}

function receive(text: string): void {
  let message: Message;
  try {
    message = JSON.parse(text) as Message;
  } catch {
    // What is no JSON is not answered.
    return;
  }
  let out: string[];
  let exited: number | undefined;
  try {
    out = server.handle(message, text);
    exited = server.exited();
  } catch (e) {
    // A server that cannot be started again (src/wasm.ts starts another
    // where the compiler stops): the editor starts the process again.
    console.error(e instanceof Error ? e.message : String(e));
    exit(1);
    return;
  }
  for (const text of out) process.stdout.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
  if (exited !== undefined) exit(exited);
}

// Each message is framed with a Content-Length header.
let pending: Buffer = Buffer.alloc(0);
process.stdin.on('data', (chunk: Buffer) => {
  pending = pending.length === 0 ? chunk : Buffer.concat([pending, chunk]);
  for (;;) {
    const head = pending.indexOf('\r\n\r\n');
    if (head < 0) return;
    const length = /^content-length:\s*(\d+)\s*$/im.exec(pending.toString('latin1', 0, head));
    const body = head + 4;
    if (!length) {
      pending = pending.subarray(body);
      continue;
    }
    const end = body + Number(length[1]);
    if (pending.length < end) return;
    const message = pending.toString('utf8', body, end);
    pending = pending.subarray(end);
    receive(message);
  }
});
process.stdin.on('end', () => exit(server.shutdownReceived() ? 0 : 1));

// An editor that died without a word leaves no server behind.
const editor = Number(process.argv.find((arg) => arg.startsWith('--clientProcessId='))?.split('=')[1]);
if (Number.isInteger(editor)) {
  setInterval(() => {
    try {
      process.kill(editor, 0);
    } catch {
      process.exit(1);
    }
  }, 3000).unref();
}

console.error('Encantis Language Server started');
