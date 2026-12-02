// =============================================================================
// Encantis VS Code Web Extension
// Provides syntax highlighting, LSP, and WAT preview for .ents files
// =============================================================================

import * as vscode from 'vscode';
import { LanguageClient, type LanguageClientOptions } from 'vscode-languageclient/browser';

import { loadWasm } from '../wasm';
import { registerWatPreview } from '../watPreviewProvider';

let client: LanguageClient | undefined;

// How often the client is started again after the server stopped: as the
// desktop client does for a server that died, 4 times in 3 minutes.
const RESTARTS = 4;
const RESTART_WINDOW_MS = 3 * 60 * 1000;

export function activate(context: vscode.ExtensionContext): void {
  // The Rust server and compiler, one WebAssembly module (dist/encantis.wasm)
  // read as any file of the extension is: the worker is given its bytes, and
  // the preview compiles with it here.
  let wasm: Thenable<Uint8Array> | undefined;
  const wasmBytes = () => {
    wasm ??= vscode.workspace.fs.readFile(vscode.Uri.joinPath(context.extensionUri, 'dist/encantis.wasm'));
    return wasm;
  };

  // -------------------------------------------------------------------------
  // Language Server (WebWorker-based)
  // -------------------------------------------------------------------------

  const serverMain = vscode.Uri.joinPath(context.extensionUri, 'dist/web/server.js');
  const worker = new Worker(serverMain.toString(true));

  // Every document of the language: in a web editor files are not file:
  // URIs (vscode-vfs: on github.dev, vscode-test-web: under test).
  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ language: 'encantis' }],
  };

  const started = new LanguageClient('encantisLanguageServer', 'Encantis Language Server', clientOptions, worker);
  client = started;
  // The server, in a worker, has no file system: it asks for the files a
  // document imports, which are read through the workspace's.
  started.onRequest('encantis/readFile', async (uri: string): Promise<string | null> => {
    try {
      return new TextDecoder().decode(await vscode.workspace.fs.readFile(vscode.Uri.parse(uri)));
    } catch {
      return null;
    }
  });
  // The workspace's .ents files, for the server's Go to Symbol in Workspace
  started.onRequest('encantis/findFiles', async (): Promise<string[]> => {
    const files = await vscode.workspace.findFiles('**/*.ents', '**/node_modules/**');
    return files.map((uri) => uri.toString());
  });
  // The server stopped on something (a panic of the compiler) and is a new
  // one, in the same worker, that knows no document: started again, the
  // client gives it the open ones. (On desktop the server's process ends,
  // and the client starts another.)
  const restarts: number[] = [];
  started.onNotification('encantis/stopped', ({ message }: { message: string }) => {
    const now = Date.now();
    while (restarts.length > 0 && now - restarts[0] > RESTART_WINDOW_MS) restarts.shift();
    if (restarts.length >= RESTARTS) {
      vscode.window.showErrorMessage(`The Encantis language server stopped ${RESTARTS + 1} times in the last 3 minutes and is not started again: ${message}`);
      return;
    }
    restarts.push(now);
    started.warn(`${message}. Starting again.`);
    setTimeout(async () => {
      try {
        await started.stop();
        await started.start();
      } catch (e) {
        started.error('The Encantis language server did not start again', e);
      }
    }, 0);
  });
  // The worker has the module before the client's first message.
  wasmBytes().then(
    (bytes) => {
      worker.postMessage({ encantisWasm: bytes });
      started.start();
    },
    (e) => vscode.window.showErrorMessage(`The Encantis language server could not be loaded: ${e instanceof Error ? e.message : String(e)}`),
  );

  // -------------------------------------------------------------------------
  // WAT Preview Feature (not optimized: binaryen is for the desktop)
  // -------------------------------------------------------------------------

  registerWatPreview(context, async () => loadWasm(await wasmBytes()));
}

export function deactivate(): Thenable<void> | undefined {
  return client?.stop();
}
