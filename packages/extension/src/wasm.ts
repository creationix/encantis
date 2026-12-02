// =============================================================================
// The Rust language server and compiler (crates/encantis-wasm), as the one
// WebAssembly module both extensions ship (dist/encantis.wasm): the server
// their language servers run, and the compile step of the WAT preview.
// Nothing here needs Node or VS Code. `../wasm` is what scripts/wasm.ts
// builds.
// =============================================================================

import { compileToWat, initSync, Server } from '../wasm/encantis_wasm.js';

let wasmModule: WebAssembly.Module | undefined;
// Each time the module is instantiated anew, the servers of before are gone.
let generation = 0;
const live = new Set<Server>();

// Compiles and instantiates the module, once: `bytes` are those of
// dist/encantis.wasm. Everything else here needs it done.
export function loadWasm(bytes: Uint8Array | ArrayBuffer): void {
  if (wasmModule) return;
  const module = new WebAssembly.Module(bytes as BufferSource);
  initSync({ module });
  wasmModule = module;
}

// After a trap (a panic of the compiler, which aborts; a stack that ran
// out, the module's or the JavaScript engine's) the instance is of no use:
// its stack pointer and whatever it had borrowed are as the trap left them.
// So it is replaced by a new one, with nothing in it. The objects of the old
// one are let go without a call into the new one.
function restart(): void {
  for (const server of live) (server as unknown as { __destroy_into_raw(): number }).__destroy_into_raw();
  live.clear();
  generation++;
  initSync({ module: wasmModule as WebAssembly.Module });
}

// What the module stopped with, after it is replaced
export class CompilerStopped extends Error {
  constructor(cause: unknown) {
    super(`the Encantis compiler stopped: ${cause instanceof Error ? cause.message : String(cause)}`);
    this.name = 'CompilerStopped';
  }
}

function guarded<T>(run: () => T): T {
  if (!wasmModule) throw new Error('the Encantis compiler is not loaded');
  try {
    return run();
  } catch (e) {
    restart();
    throw new CompilerStopped(e);
  }
}

// --- The language server ---

type Id = number | string;
type Position = { line: number; character: number };
type Change = { range?: { start: Position; end: Position }; text: string };
export type Message = {
  jsonrpc?: string;
  id?: Id;
  method?: string;
  params?: {
    textDocument?: { uri?: string; languageId?: string; version?: number; text?: string };
    contentChanges?: Change[];
  };
};
type Doc = { uri: string; languageId: string; version: number; text: string };

// The start of a message as the server writes it: its id, if it has one,
// then its method, if it has one
const HEAD = /^\{"jsonrpc":"2\.0",(?:"id":(-?\d+|"[^"\\]*"|null),)?"(?:method":"([^"\\]*)"|result"|error")/;

function offsetAt(text: string, position: Position): number {
  const ends = /\r\n|\r|\n/g;
  let at = 0;
  for (let line = 0; line < position.line; line++) {
    ends.lastIndex = at;
    const end = ends.exec(text);
    if (!end) return text.length;
    at = end.index + end[0].length;
  }
  ends.lastIndex = at;
  const end = ends.exec(text);
  return Math.min(at + position.character, end ? end.index : text.length);
}

function edited(text: string, change: Change): string {
  if (!change.range) return change.text;
  const start = offsetAt(text, change.range.start);
  const end = offsetAt(text, change.range.end);
  return text.slice(0, start) + change.text + text.slice(Math.max(start, end));
}

// The language server on no transport: given each JSON-RPC message of the
// client, it gives the messages to send, each as JSON. With `readFile` (the
// text of a file of the disk by its path, or null) it is the desktop server;
// without, the web server, which asks the client for a file
// (encantis/readFile). Both ask the client for the workspace's files
// (encantis/findFiles).
//
// The server is the Rust one, which a panic of the compiler stops for good.
// So this keeps what it would need to start another: how the client
// initialized it, and the text of each open document. Where the module
// stops, a new server is given those again, and the client is not told,
// except that
// - a request that stopped it, and the requests it had not answered yet, are
//   answered with an error;
// - a document whose text stopped it (as it was opened or changed, or as
//   what the client was asked for it came in) is not given to the new
//   server: it has one diagnostic that says so (as the TypeScript server
//   showed `Internal compiler error`), and is tried again when it changes.
export class LanguageServer {
  private server: Server | undefined;
  private made = -1;
  private initialize: string | undefined;
  private initialized: string | undefined;
  private readonly docs = new Map<string, Doc>();
  // The documents the server is not given, each with why
  private readonly stopped = new Map<string, string>();
  // The client's requests not answered yet, and the server's: each of those
  // with the document it was made for
  private readonly unanswered = new Set<Id>();
  private readonly asking = new Map<Id, string | undefined>();

  constructor(private readonly readFile?: (path: string) => string | null) {}

  private get current(): Server {
    if (!this.server || this.made !== generation) {
      this.server = guarded(() => new Server(this.readFile ?? null));
      this.made = generation;
      live.add(this.server);
    }
    return this.server;
  }

  // What the server sends for a message; `uri` is the document it is about.
  private give(text: string, uri: string | undefined): string[] {
    const server = this.current;
    const out = guarded(() => server.handle(text));
    for (const sent of out) {
      // A request of the server's has a method and an id, an answer the id.
      // The server writes them first: a long answer is not parsed for them.
      const head = HEAD.exec(sent);
      const { id, method } = head ? { id: head[1] === undefined ? undefined : (JSON.parse(head[1]) as Id), method: head[2] } : (JSON.parse(sent) as Message);
      if (id === undefined) continue;
      if (method !== undefined) this.asking.set(id, uri);
      else this.unanswered.delete(id);
    }
    return out;
  }

  private diagnostic(uri: string): string {
    const range = { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
    const message = `Internal compiler error: ${this.stopped.get(uri)}`;
    return JSON.stringify({ jsonrpc: '2.0', method: 'textDocument/publishDiagnostics', params: { uri, diagnostics: [{ severity: 1, range, message, source: 'encantis' }] } });
  }

  private open(doc: Doc): string {
    return JSON.stringify({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: doc } });
  }

  // The module stopped, and is a new one: a server is started as the client
  // started it and given the open documents, but `culprit`, and any that
  // stops it again.
  private restore(stop: CompilerStopped, culprit: string | undefined): string[] {
    const out: string[] = [];
    for (const id of this.unanswered) out.push(JSON.stringify({ jsonrpc: '2.0', id, error: { code: -32603, message: stop.message } }));
    this.unanswered.clear();
    const refuse = (uri: string, why: string) => {
      this.stopped.set(uri, why);
      out.push(this.diagnostic(uri));
    };
    if (culprit !== undefined && this.docs.has(culprit)) refuse(culprit, stop.message);
    again: for (;;) {
      this.asking.clear();
      // What a server answers these with, the client has had.
      if (this.initialize !== undefined) this.give(this.initialize, undefined);
      if (this.initialized !== undefined) this.give(this.initialized, undefined);
      this.asking.clear();
      const sent: string[] = [];
      for (const doc of this.docs.values()) {
        if (this.stopped.has(doc.uri)) continue;
        try {
          sent.push(...this.give(this.open(doc), doc.uri));
        } catch (e) {
          if (!(e instanceof CompilerStopped)) throw e;
          refuse(doc.uri, e.message);
          continue again;
        }
      }
      out.push(...sent);
      return out;
    }
  }

  // Takes a message of the client and gives the messages to send it, each
  // as JSON, in order. `text` is the message as JSON, where the caller has it.
  handle(message: Message, text: string = JSON.stringify(message)): string[] {
    const { id, method, params } = message;
    let uri = params?.textDocument?.uri;
    if (method === undefined) {
      // An answer, to a request of this server's or of one before it
      if (id === undefined || !this.asking.has(id)) return [];
      uri = this.asking.get(id);
      this.asking.delete(id);
    } else if (method === 'initialize') {
      this.initialize = text;
    } else if (method === 'initialized') {
      this.initialized = text;
    } else if (method === 'textDocument/didOpen' && uri !== undefined) {
      const { languageId = 'encantis', version = 0, text: opened = '' } = params?.textDocument ?? {};
      this.docs.set(uri, { uri, languageId, version, text: opened });
    } else if (method === 'textDocument/didChange' && uri !== undefined) {
      const doc = this.docs.get(uri);
      if (doc) {
        for (const change of params?.contentChanges ?? []) doc.text = edited(doc.text, change);
        doc.version = params?.textDocument?.version ?? doc.version;
      }
    } else if (method === 'textDocument/didClose' && uri !== undefined) {
      this.docs.delete(uri);
      if (this.stopped.delete(uri)) return [JSON.stringify({ jsonrpc: '2.0', method: 'textDocument/publishDiagnostics', params: { uri, diagnostics: [] } })];
    }
    if (method !== undefined && id !== undefined) this.unanswered.add(id);

    // A document the server was not given: tried again as it changes, and
    // nothing is known of it until then.
    if (method !== undefined && uri !== undefined && this.stopped.has(uri)) {
      const doc = this.docs.get(uri);
      if (method === 'textDocument/didChange' && doc) {
        text = this.open(doc);
        this.stopped.delete(uri);
      } else {
        if (id === undefined) return [];
        this.unanswered.delete(id);
        return [JSON.stringify({ jsonrpc: '2.0', id, result: null })];
      }
    }

    try {
      return this.give(text, uri);
    } catch (e) {
      if (!(e instanceof CompilerStopped)) throw e;
      // A request is answered with the error (it is among the unanswered),
      // and its document stays: what was asked stopped the server, as far
      // as is known, not the text.
      return this.restore(e, method !== undefined && id !== undefined ? undefined : uri);
    }
  }

  // Once the client has sent `exit`: the code to end with, 0 after a
  // `shutdown` request and 1 without one
  exited(): number | undefined {
    const server = this.current;
    return guarded(() => server.exited());
  }

  shutdownReceived(): boolean {
    const server = this.current;
    return guarded(() => server.shutdownReceived());
  }
}

// --- The compiler ---

export type Compiled = { wat: string } | { error: string } | { missing: string[] };

// The program a file is the entry of, compiled to WAT, or why it is not (the
// text of a WAT comment). `read(path)` is a file's text, null where there is
// no such file, and undefined for a file not read yet: the answer is then
// the files to read before asking again. Throws CompilerStopped where the
// compiler stopped on the program.
export function compileProgram(path: string, withTests: boolean, read: (path: string) => string | null | undefined): Compiled {
  return JSON.parse(guarded(() => compileToWat(path, withTests, read))) as Compiled;
}
