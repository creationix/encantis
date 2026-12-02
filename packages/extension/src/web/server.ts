// Encantis language server, web (worker) entry point: the Rust server
// (crates/encantis-lsp, as a WebAssembly module) on the worker's messages.
// A worker has no file system, and need not be able to fetch the extension's
// files: the extension sends the module's bytes ({ encantisWasm }) before the
// client's first message.
import { CompilerStopped, LanguageServer, loadWasm } from '../wasm';

declare const self: DedicatedWorkerGlobalScope;

// A file a document imports, where it is not open, is read by the editor,
// which has the file system (the web extension answers encantis/readFile).
let server: LanguageServer | undefined;

type Message = { id?: number | string; method?: string; encantisWasm?: Uint8Array };

self.onmessage = (event: MessageEvent<Message>) => {
  const message = event.data;
  if (!server) {
    if (!message.encantisWasm) return;
    loadWasm(message.encantisWasm);
    server = new LanguageServer();
    return;
  }
  try {
    for (const out of server.handle(JSON.stringify(message))) self.postMessage(JSON.parse(out));
    // A client that starts again (see below) says exit, then initialize.
    if (server.exited() !== undefined) server = new LanguageServer();
  } catch (e) {
    if (!(e instanceof CompilerStopped)) throw e;
    // The server is a new one, which knows no document: the extension
    // starts the client again, which gives it the open ones.
    if (message.id !== undefined && message.method !== undefined) {
      self.postMessage({ jsonrpc: '2.0', id: message.id, error: { code: -32603, message: e.message } });
    }
    self.postMessage({ jsonrpc: '2.0', method: 'encantis/stopped', params: { message: e.message } });
  }
};
