// The language server over stdin and stdout, for an editor or an agent that
// starts it as a command (`encantis lsp`) rather than as VS Code's extension.
// It reads what it is not given from disk: the files a document imports,
// and the workspace's .ents files, which it finds in the folders the client
// names when it starts.

import { createConnection, ProposedFeatures } from 'vscode-languageserver/node';
import { readSource, sourceFiles } from './disk';
import { startServer } from './serve';

export function serveStdio(): void {
  // stdout carries the protocol, so what is logged goes to stderr, which a
  // client keeps as the server's log.
  const log = (...args: unknown[]) => console.error(...args);
  console.log = log;
  console.info = log;
  console.debug = log;
  console.warn = log;
  const connection = createConnection(ProposedFeatures.all, process.stdin, process.stdout);
  startServer(connection, {
    readFile: readSource,
    findFiles: sourceFiles,
  });
}
