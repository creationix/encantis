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

export function wasmLoaded(): boolean {
  return wasmModule !== undefined;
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

// The language server on no transport: given each JSON-RPC message of the
// client as text, it gives the messages to send. With `readFile` (the text
// of a file of the disk by its path, or null) it is the desktop server;
// without, the web server, which asks the client for a file
// (encantis/readFile). Both ask the client for the workspace's files
// (encantis/findFiles).
//
// `handle` throws CompilerStopped where the module trapped: the server is
// then a new one, which knows no document and has not been initialized.
export class LanguageServer {
  private server: Server | undefined;
  private made = -1;

  constructor(private readonly readFile?: (path: string) => string | null) {}

  private get current(): Server {
    if (!this.server || this.made !== generation) {
      this.server = guarded(() => new Server(this.readFile ?? null));
      this.made = generation;
      live.add(this.server);
    }
    return this.server;
  }

  handle(message: string): string[] {
    const server = this.current;
    return guarded(() => server.handle(message));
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

export type Compiled = { wat: string } | { error: string } | { missing: string[] };

// The program a file is the entry of, compiled to WAT, or why it is not (the
// text of a WAT comment). `read(path)` is a file's text, null where there is
// no such file, and undefined for a file not read yet: the answer is then
// the files to read before asking again.
export function compileProgram(path: string, withTests: boolean, read: (path: string) => string | null | undefined): Compiled {
  return JSON.parse(guarded(() => compileToWat(path, withTests, read))) as Compiled;
}
