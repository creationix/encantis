// Encantis language server, web (worker) entry point: the Rust server
// (crates/encantis-lsp, as a WebAssembly module) on the worker's messages.
// A worker has no file system, and need not be able to fetch the extension's
// files: the extension sends the module's bytes ({ encantisWasm }) before the
// client's first message.
import { LanguageServer, loadWasm, type Message } from '../wasm';

declare const self: DedicatedWorkerGlobalScope;

// A file a document imports, where it is not open, is read by the editor,
// which has the file system (the web extension answers encantis/readFile).
let server: LanguageServer | undefined;

self.onmessage = (event: MessageEvent<Message & { encantisWasm?: Uint8Array }>) => {
  const message = event.data;
  if (!server) {
    if (!message.encantisWasm) return;
    loadWasm(message.encantisWasm);
    server = new LanguageServer();
    return;
  }
  for (const out of server.handle(message)) self.postMessage(JSON.parse(out));
  // A client that is started again says exit, then initialize.
  if (server.exited() !== undefined) server = new LanguageServer();
};
