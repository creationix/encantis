// =============================================================================
// Encantis Language Server
// Provides diagnostics, hover, definition and references for .ents files.
// Shared by the desktop (Node)
// and web (worker) entry points, which only differ in how they connect.
// =============================================================================

import {
  TextDocuments,
  Diagnostic as LSPDiagnostic,
  DiagnosticSeverity,
  DiagnosticTag,
  type InitializeParams,
  type InitializeResult,
  TextDocumentSyncKind,
  type TextDocumentPositionParams,
  type Hover,
  type Location,
  type ReferenceParams,
  type DocumentLink,
  type DocumentLinkParams,
  type DocumentSymbol,
  type DocumentSymbolParams,
  type SymbolInformation,
  type WorkspaceSymbolParams,
  type Position,
  type Range,
  SymbolKind,
  type DocumentHighlight,
  type InlayHint,
  type InlayHintParams,
  type DocumentHighlightParams,
  DocumentHighlightKind,
  type PrepareRenameParams,
  type CompletionItem,
  type CompletionParams,
  type SignatureHelp,
  type SignatureHelpParams,
  type RenameParams,
  type WorkspaceEdit,
  LSPErrorCodes,
  ResponseError,
  MarkupKind,
  SemanticTokensBuilder,
  SemanticTokensLegend,
  type Connection,
  DidChangeWatchedFilesNotification,
  FileChangeType,
  type DidChangeWatchedFilesParams,
  type CallHierarchyItem,
  type CallHierarchyIncomingCall,
  type CallHierarchyOutgoingCall,
  type CodeAction,
  CodeActionKind,
  type CodeActionParams,
  MessageType,
  ShowMessageNotification,
  type TextDocumentEdit,
} from 'vscode-languageserver/lib/common/api';

import { TextDocument } from 'vscode-languageserver-textdocument';

import { parse } from '@encantis/compiler/parser';
import { type ImportDecl, type ImportItem, importedAlone, importedLocal, type Module, type Pattern, type Span, walkModule } from '@encantis/compiler/ast';
import { BUILTIN_NAMES, fieldNamedAt, genericDeclaring, namedPartAt, type ProgramCheckResult, type TypeCheckResult, typecheck, typecheckProgram } from '@encantis/compiler/checker';
import { getSourceImports, loadModule, realPathOf, resolveModulePath } from '@encantis/compiler/loader';
import { buildMeta, type MetaError, type MetaHint, type MetaOptions, type MetaOutput, type MetaSymbol } from '@encantis/compiler/meta';
import { formatEncantis, formatLine } from '@encantis/compiler/formatter';
import { namesIn, recoverParse, untrusted } from './recover';
import { leftOutSymbols, outline } from './outline';
import { BUILTIN_DOCS, BUILTINS, builtinText, CONVERSIONS, TYPE_DOCS } from './words';
import { complete, signatureHelp } from './complete';
import { type Call, callsOf, type Holder, holderNamedAt, holdersOf, type Target } from './calls';
import { bindingShown, inlayHints } from './hints';
import { applyRename, planOfField, planRename, type RenamePlan, refusedName } from './rename';
import { fieldAt, fieldDeclared, fieldLocations, fieldReferences, payloadFieldNamed, rename, renamedAlone, resultReferences, leftOutNameAt, clashingVariantAt, hover as queryHover } from '@encantis/compiler/queries';
import { fileOf, pathFor, pathOf, sameFileSystem, uriFor, uriOf } from './paths';
import { literalAt, nameAfter, pieceAt } from './scan';
import { checkedAlone, exportedAt, type FieldFound, type FileFields, fieldsOf, fieldsTo, type Files, importedIn, exportedNameIn, importersOf, importsAlone, referencesTo, sameNameIn, type SharedName, sharedNamed, sharedNames } from './shared';
import { typeToString } from '@encantis/compiler/types';
import { branchGroupAt, branchHoverAt, labelAt, type BranchGroup } from '@encantis/compiler/branches';


// Convert symbol kind to display prefix
function kindToPrefix(kind: MetaSymbol['kind']): string {
  switch (kind) {
    case 'param': return 'input';
    case 'local': return 'let';
    case 'global': return 'global';
    case 'data': return 'data';
    case 'def': return 'def';
    case 'func': return 'func';
    case 'type': return 'type';
    case 'typeparam':
    case 'comptime': return 'comptime';
    case 'variant': return 'variant';
    default: return '';
  }
}

// Where each name a set statement assigns is written
function setTargets(module: Module): Set<number> {
  const found = new Set<number>();
  const add = (pattern: Pattern): void => {
    if (pattern.kind === 'IdentPattern') {
      found.add(pattern.span.start);
      return;
    }
    for (const element of pattern.elements) {
      if (element.kind === 'named') found.add(namedPartAt(element));
      else add(element.pattern);
    }
  };
  walkModule(module, { visitPatternAssign: (stmt) => add(stmt.pattern) });
  return found;
}

// The offset of a position of a text
function offsetAt(text: string, position: { line: number; character: number }): number {
  let offset = 0;
  for (let line = 0; line < position.line; line++) {
    const next = text.indexOf('\n', offset);
    if (next < 0) return text.length;
    offset = next + 1;
  }
  return offset + position.character;
}

// Format symbol display using proper Encantis syntax
// A parameter or local that is a refused value has no type to show: what it
// is and its name (MetaSymbol.refused)
function refusedDisplay(symbol: MetaSymbol): string {
  const kind = symbol.kind === 'param' ? 'input' : symbol.kind === 'def' || symbol.kind === 'global' || symbol.kind === 'data' ? symbol.kind : 'let';
  return `${kind} ${symbol.name}`;
}

function formatSymbolDisplay(symbol: MetaSymbol, typeStr: string): string {
  switch (symbol.kind) {
    case 'global':
      return `global ${symbol.name}: ${typeStr}`;
    case 'local':
      return `let ${symbol.name}: ${typeStr}`;
    case 'param':
      return `input ${symbol.name}: ${typeStr}`;
    case 'func': {
      // Format as "func name(params) -> returns" instead of "func name: type"
      // typeStr is like "(y:f64,x:f64)->f64" or "(x:f64)->()" for void return
      const arrowIdx = typeStr.indexOf('->');
      if (arrowIdx !== -1) {
        const params = typeStr.slice(0, arrowIdx);
        const returns = typeStr.slice(arrowIdx + 2);
        // Show "-> returns" only if not void "()"
        const returnPart = returns === '()' ? '' : ` -> ${returns}`;
        return `${symbol.inline ? 'inline func' : 'func'} ${symbol.name}${params}${returnPart}`;
      }
      // Fallback if no arrow (shouldn't happen for functions)
      return `${symbol.inline ? 'inline func' : 'func'} ${symbol.name}: ${typeStr}`;
    }
    case 'type':
      return `type ${symbol.name} = ${typeStr}`;
    case 'data':
      return symbol.value
        ? `data ${symbol.name}: ${typeStr} = ${symbol.value}`
        : `data ${symbol.name}: ${typeStr}`;
    case 'def':
      return symbol.value
        ? `def ${symbol.name}: ${typeStr} = ${symbol.value}`
        : `def ${symbol.name}: ${typeStr}`;
    // A generic's comptime parameters, as they are declared
    case 'typeparam':
    case 'comptime':
      return `comptime ${symbol.name}: ${typeStr}`;
    // A variant, with its tag
    case 'variant':
      return `variant ${symbol.name}: ${typeStr}${symbol.value !== undefined ? ` = ${symbol.value}` : ''}`;
    default:
      return `${symbol.name}: ${typeStr}`;
  }
}

// A type as hover shows it, formatted, but for the name a function of another
// module given for a comptime parameter starts with, which names its file as
// it is (g (x/lib.ents)(x: u32) -> u32): formatted, it would read as a call
function formatShown(text: string): string {
  const named = /^([^\s()]+ \([^()]*\.ents\))(\(.*)$/s.exec(text);
  return named ? `${named[1]}${formatLine(named[2])}` : formatLine(text);
}

// What a hint says beyond its type, below it: for x.f(a) the call it is, the
// function a call calls (an instance of a generic), and what the name is in
// each instance (each application, for a generic type).
// The labels and types it names hold test names, which may hold backticks:
// each is a code span of its own (codeSpan).
function hintDetails(hint: MetaHint, meta: MetaOutput): string {
  const parts: string[] = [];
  const call = hint.as !== undefined ? `the call ${codeSpan(hint.as)}` : '';
  if (hint.calls !== undefined) parts.push(call ? `${call}, which calls ${codeSpan(hint.calls)}` : `calls ${codeSpan(hint.calls)}`);
  else if (call) parts.push(call);
  const listed = (hint.instances ?? []).map(i => {
    const type = formatShown(meta.types[i.type]?.type ?? 'unknown');
    return `- in ${i.in.map(n => codeSpan(n)).join(', ')}: ${codeSpan(type)}`;
  });
  if (hint.more !== undefined) listed.push(`- and ${hint.more} more instance${hint.more === 1 ? '' : 's'}`);
  if (listed.length > 0) parts.push(listed.join('\n'));
  return parts.map(p => `\n\n${p}`).join('');
}

// What hover says of a nested function, where it is declared, called or
// given, and of a variable one captures, as `encantis hover` does (reference
// 3.4): nested in `by_distance`; captures center, compared (writes compared)
function nestedDetails(analysis: Analysis, offset: number): string {
  const found = queryHover(analysis.text, analysis.module, analysis.check, offset);
  const parts = [
    ...(found?.nestedIn !== undefined ? [`nested in ${codeSpan(found.nestedIn)}`] : []),
    ...(found?.captures !== undefined ? [`captures ${found.captures}`] : []),
    ...(found?.capturedFrom !== undefined ? [`captured from ${codeSpan(found.capturedFrom)}`] : []),
  ];
  // One in a generic's body: its signature in each instance, as code, where
  // they differ
  const listed = (found?.nestedIn === undefined ? [] : (found.instances ?? [])).map((i) => `- in ${i.in.map((n) => codeSpan(n)).join(', ')}: ${codeSpan(i.type)}`);
  if (found?.nestedIn !== undefined && found.more !== undefined) listed.push(`- and ${found.more} more instance${found.more === 1 ? '' : 's'}`);
  return (parts.length > 0 ? `\n\n${parts.join('; ')}` : '') + (listed.length > 0 ? `\n\n${listed.join('\n')}` : '');
}

// Markdown code of `text`, which may hold backticks (a test's name is any
// string): delimited by a run of backticks longer than any in it, and set
// apart by a space where it starts or ends with one (CommonMark)
function codeSpan(text: string): string {
  const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  const fence = '`'.repeat(longest + 1);
  const pad = text.startsWith('`') || text.endsWith('`') ? ' ' : '';
  return `${fence}${pad}${text}${pad}${fence}`;
}

// An analysis of a document's text, for the queries
interface Analysis {
  // The document's text it is of
  text: string;
  meta: MetaOutput;
  module: Module;
  // The checker's result the meta was built from
  check: TypeCheckResult;
  // Where the text does not parse, what was left out for the rest to parse
  // (see recoverParse), and the declarations of the rest whose analysis can
  // differ from the one the text will have once that is written again (see
  // untrusted). No place in either is answered for, and the uses of a name
  // written in either are not all known.
  recovered?: { leftOut: Span[]; untrusted: Span[]; unseenNames: Set<string> };
  // The text of each file of the document's program, by its path, where the
  // document imports other source files
  sources?: Map<string, string>;
  // The program's paths of a file read by another path first (aliasesOf)
  aliases?: ReadonlyMap<string, string>;
}

// The source import an offset of a module's text is in, and the item of it
function importItemAt(module: Module, offset: number): { decl: ImportDecl; item: ImportItem } | null {
  for (const decl of getSourceImports(module, true)) {
    const item = decl.items.find((i) => offset >= i.span.start && offset < i.span.end);
    if (item) return { decl, item };
  }
  return null;
}

// -----------------------------------------------------------------------------
// Semantic Tokens
// -----------------------------------------------------------------------------

// Standard LSP token types
const tokenTypes = [
  'type',       // 0 - type names
  'function',   // 1 - function names
  'parameter',  // 2 - input parameters
  'variable',   // 3 - locals
  'property',   // 4 - struct field access
  'string',     // 5 - string literals
  'number',     // 6 - numeric literals
  'macro',      // 7 - def constants (compile-time)
];

// Standard LSP token modifiers (bit flags)
const tokenModifiers = [
  'declaration',    // 1 << 0 = 1 - symbol declaration/definition
  'readonly',       // 1 << 1 = 2 - for def constants
  'static',         // 1 << 2 = 4 - for globals
  'defaultLibrary', // 1 << 3 = 8 - (unused, standard LSP modifier)
  'input',          // 1 << 4 = 16 - for input parameters
];

const tokenLegend: SemanticTokensLegend = {
  tokenTypes,
  tokenModifiers,
};

// Map symbol kinds to token type index
function symbolKindToTokenType(kind: MetaSymbol['kind']): number {
  switch (kind) {
    case 'type':
    case 'typeparam':
      return 0; // type
    case 'func':
    case 'comptime':
      return 1; // function (a comptime function parameter stands for one)
    case 'param':
      return 2; // parameter (input)
    case 'local':
      return 3; // variable
    case 'global':
      return 3; // variable (with static modifier)
    case 'data':
      return 7; // macro (data section allocation)
    case 'def':
    case 'variant':
      return 7; // macro (compile-time constant; a variant is a constant of its enum)
    default:
      return 3; // variable
  }
}

// Get modifiers for a symbol
function symbolKindToModifiers(kind: MetaSymbol['kind'], isDef: boolean): number {
  let modifiers = 0;
  if (isDef) {
    modifiers |= 1; // declaration
  }
  if (kind === 'def' || kind === 'data') {
    modifiers |= 2; // readonly
  }
  if (kind === 'global') {
    modifiers |= 4; // static
  }
  if (kind === 'param') {
    modifiers |= 16; // input
  }
  return modifiers;
}

// -----------------------------------------------------------------------------
// Connection Setup
// -----------------------------------------------------------------------------

export interface ServerOptions {
  // Reads a source file the editor does not have open: its text, or null.
  // The desktop server reads the file system.
  readFile?: (path: string) => Promise<string | null>;
  // Reads a file of another file system by its URI (a web editor's,
  // vscode-vfs:), where readFile reads none: the web server asks the editor.
  readUri?: (uri: string) => Promise<string | null>;
  // The URIs of the workspace's .ents files, for Go to Symbol in Workspace
  // and for what a rename has to check, in the folders the client named when
  // it started (their URIs): VS Code finds them (the extensions answer
  // encantis/findFiles), `encantis lsp` reads the folders. A listing that is
  // not all of them says why (FoundFiles).
  findFiles?: (folders: string[]) => Promise<string[] | FoundFiles>;
}

// The files a listing found, and where it is not all of them, why: a folder
// it could not read, a limit it stopped at
export interface FoundFiles {
  uris: string[];
  incomplete?: string;
}

// An error message with the places it says (`first declared at 1:15`, `at
// lib.ents:2:3`) left out: a rename moves them, and the error is the same.
function withoutPlaces(message: string): string {
  return message.replace(/\b\d+:\d+\b/g, 'L:C');
}

// A place in a text that edits made, in the text they were made to: one in
// what an edit wrote is in what it replaced, or, for a shorthand written out
// (`x: z`, `w: x`), where the shorthand starts (`from`). The edits are in
// order.
type TextEdit = { start: number; end: number; newText: string; from?: number };
function offsetBeforeEdits(edits: TextEdit[], offset: number): number {
  let shift = 0;
  for (const edit of edits) {
    const start = edit.start + shift;
    if (offset < start) break;
    if (offset < start + edit.newText.length) return edit.from ?? edit.start + Math.min(offset - start, edit.end - edit.start);
    shift += edit.newText.length - (edit.end - edit.start);
  }
  return offset - shift;
}

export function startServer(connection: Connection, options: ServerOptions = {}): void {
  const documents = new TextDocuments(TextDocument);

  // The last analysis of each document
  const analysisCache = new Map<string, Analysis>();
  // The last analysis of each document's text where all of it parsed: what
  // completion knows of the declarations of a function being written, which
  // the analysis of the text as it is leaves out (see recoverParse)
  const lastParsed = new Map<string, Analysis>();

  // The analysis of a document's text as it is now, or none: an analysis of
  // older text, where the name at a place was another one or meant
  // something else, answers nothing.
  function analysisOf(uri: string, text: string): Analysis | null {
    const cached = analysisCache.get(uri);
    return cached && cached.text === text ? cached : null;
  }

  // Whether an analysis answers for what is at an offset: one of the text
  // as it parses does; one with what is broken left out outside of that,
  // where the declaration the offset is in is as it will be once that is
  // written again.
  function answersAt(analysis: Analysis, offset: number): boolean {
    const recovered = analysis.recovered;
    const within = (span: Span) => offset >= span.start && offset < span.end;
    return !recovered || (!recovered.leftOut.some(within) && !recovered.untrusted.some(within));
  }

  // What a hint or a symbol shows as its value. Where what was left out of
  // the text can hold data, the address of data is not known: the data of
  // the rest is laid out after less.
  function shownValue<T extends { value?: string }>(analysis: Analysis, shown: T): T {
    return analysis.recovered && shown.value?.startsWith('0x') ? { ...shown, value: undefined } : shown;
  }

  // Whether it answers for a symbol: also where it is defined
  function answersFor(analysis: Analysis, document: TextDocument, symbol: MetaSymbol): boolean {
    const [line, character] = symbol.def.split(':').map(Number);
    return answersAt(analysis, document.offsetAt({ line, character }));
  }

  // A document that imports other source files is checked as part of its
  // program, so that what it imports is known: its generics are
  // instantiated and checked, and the instances' errors that concern this
  // document reach it. The files are the open documents where they are
  // open, and else what the server can read. Where one cannot be read the
  // document is checked on its own, by the signatures its imports write.
  // The open document of a file, found by its path: a URI made again from
  // the path need not be the one the editor gave the document (VS Code
  // encodes a drive's colon, parentheses and more).
  // One of this computer's file system is found by its real path too: a
  // file imported through a link is the open document of the file it links
  // to. A virtual file system's is found by its path alone.
  function documentAt(path: string, near: string): TextDocument | undefined {
    const open = documents.all().filter(document => sameFileSystem(document.uri, near));
    const exact = open.find(document => pathFor(document.uri) === path);
    if (exact || !near.startsWith('file:')) return exact;
    const real = realPathOf(path);
    if (real === null) return undefined;
    return open.find(document => {
      const own = pathFor(document.uri);
      return own !== null && (realPathOf(own) ?? own) === real;
    });
  }

  // `instead`: the texts of other files, by path or by file (fileOf), to check
  // the program with in place of theirs. `read`: given the path of each file the program asks
  // for, also where it does not load (one missing, one that does not parse).
  async function programOf(
    uri: string,
    text: string,
    instead: ReadonlyMap<string, string> = new Map(),
    read?: Set<string>,
  ): Promise<(MetaOptions & { module: Module; program: ProgramCheckResult; aliases: ReadonlyMap<string, string> }) | null> {
    const path = pathFor(uri);
    if (!path) return null;
    const readFile = async (file: string): Promise<string | null> => {
      if (file === path) return text;
      read?.add(file);
      const given = instead.get(file) ?? (instead.size > 0 ? instead.get(fileOf(uriFor(file, uri))) : undefined);
      if (given !== undefined) return given;
      const open = documentAt(file, uri);
      if (open) return open.getText();
      if (uri.startsWith('file:')) return options.readFile ? options.readFile(file) : null;
      return options.readUri ? options.readUri(uriFor(file, uri)).catch(() => null) : null;
    };
    try {
      const load = await loadModule(path, { includeTests: true, readFile });
      if (load.errors.length > 0) return null;
      const check = typecheckProgram(load.modules, load.entry.path, { includeTests: true });
      const checkResult = check.results.get(load.entry.path);
      if (!checkResult) return null;
      // The checker's tables are keyed by the nodes of the module it checked.
      const sources = new Map([...load.modules].map(([file, loaded]) => [file, loaded.source]));
      return { module: checkResult.module, checkResult, sources, program: check, aliases: load.aliases };
    } catch {
      return null;
    }
  }

  // -----------------------------------------------------------------------------
  // Initialization
  // -----------------------------------------------------------------------------

  // The workspace's folders, as the client names them when it starts
  let folders: string[] = [];
  // Whether the client takes an edit of a document at a version of it, which
  // it does not apply to another (see onRenameRequest)
  let versionedEdits = false;

  // Whether the client takes the watching of files registered when it has
  // started (see onDidChangeWatchedFiles)
  let watchesFiles = false;

  connection.onInitialize((params: InitializeParams): InitializeResult => {
    versionedEdits = params.capabilities.workspace?.workspaceEdit?.documentChanges === true;
    watchesFiles = params.capabilities.workspace?.didChangeWatchedFiles?.dynamicRegistration === true;
    if (params.workspaceFolders?.length) folders = params.workspaceFolders.map((folder) => folder.uri);
    else if (params.rootUri) folders = [params.rootUri];
    else if (params.rootPath) folders = [uriOf(params.rootPath)];
    return {
      capabilities: {
        textDocumentSync: TextDocumentSyncKind.Incremental,
        hoverProvider: true,
        definitionProvider: true,
        documentLinkProvider: { resolveProvider: false },
        documentSymbolProvider: true,
        workspaceSymbolProvider: true,
        documentHighlightProvider: true,
        inlayHintProvider: true,
        renameProvider: { prepareProvider: true },
        completionProvider: { triggerCharacters: ['.'] },
        signatureHelpProvider: { triggerCharacters: ['(', ','], retriggerCharacters: [','] },
        referencesProvider: true,
        callHierarchyProvider: true,
        documentFormattingProvider: true,
        codeActionProvider: { codeActionKinds: [CodeActionKind.QuickFix] },
        semanticTokensProvider: {
          legend: tokenLegend,
          full: true,
        },
      },
    };
  });

  // -----------------------------------------------------------------------------
  // Document Change Handling
  // -----------------------------------------------------------------------------

  // The files each open document's program was read from, by the document's
  // URI: what the document's check says depends on them too.
  // Each file is noted as it is read, by the latest check of the document,
  // so a file that did not load (missing, or not parsing), or one read while
  // the first check runs, is one too.
  const programFiles = new Map<string, Set<string>>();
  function readBy(uri: string): Set<string> {
    const read = new Set<string>();
    programFiles.set(uri, read);
    return read;
  }

  // Whether the program of an open document reads the file of a URI: by its
  // path, or for a file of this computer's, by its real path too (one
  // imported through a link changes where it is saved)
  function readsFile(documentUri: string, uri: string): boolean {
    const path = pathFor(uri);
    const files = programFiles.get(documentUri);
    if (!path || !files || !sameFileSystem(documentUri, uri)) return false;
    if (files.has(path)) return true;
    if (!uri.startsWith('file:')) return false;
    const real = realPathOf(path) ?? path;
    for (const file of files) if ((realPathOf(file) ?? file) === real) return true;
    return false;
  }

  // The checks running for each document, by its URI: a request about one
  // waits for them, since what it answers from is not there yet (the first
  // check of a file that imports others can take seconds), and an empty
  // answer reads as "nothing here".
  const checking = new Map<string, { count: number; done: Promise<void>; resolve: () => void }>();
  // The latest check started of each document
  const generations = new Map<string, number>();
  function whenChecked<P extends { textDocument: { uri: string } }, R>(handler: (params: P) => R): (params: P) => R | Promise<Awaited<R>> {
    return (params) => {
      const pending = checking.get(params.textDocument.uri);
      return pending ? pending.done.then((): Promise<Awaited<R>> => Promise.resolve(handler(params)) as Promise<Awaited<R>>) : handler(params);
    };
  }

  documents.onDidChangeContent(change => {
    validateTextDocument(change.document);
    revalidateImporters(change.document.uri);
  });

  // The open documents whose programs have the file of this URI are checked
  // again: what it exports, and the instances it makes for them, may differ.
  function revalidateImporters(uri: string): void {
    for (const document of documents.all()) {
      if (document.uri !== uri && readsFile(document.uri, uri)) validateTextDocument(document);
    }
  }

  async function validateTextDocument(textDocument: TextDocument): Promise<void> {
    // Requests about the document wait for this check (whenChecked): it is
    // done before this returns where nothing had to be read for it.
    let check = checking.get(textDocument.uri);
    if (!check) {
      let resolve = () => {};
      const done = new Promise<void>((r) => { resolve = r; });
      check = { count: 0, done, resolve };
      checking.set(textDocument.uri, check);
    }
    check.count++;
    // A later check of the document, of this text too (a file it reads
    // changed), supersedes this one: what this one finds after waiting is
    // not published over the later one's.
    const generation = (generations.get(textDocument.uri) ?? 0) + 1;
    generations.set(textDocument.uri, generation);
    try {
      const text = textDocument.getText();
      const diagnostics: LSPDiagnostic[] = [];

      const parseResult = parse(text);

      // Handle parse errors
      if (!parseResult.module) {
        for (const error of parseResult.errors) {
          diagnostics.push({
            severity: DiagnosticSeverity.Error,
            range: offsetToRange(text, error.span.start, error.span.end),
            message: error.shortMessage || error.message,
            source: 'encantis',
          });
        }
        connection.sendDiagnostics({ uri: textDocument.uri, diagnostics });
        // The queries answer from an analysis of the text as it is now, with
        // what is broken left out (the declarations the parser stopped in, see
        // recoverParse), but for the names written there. Its errors are not
        // shown: what is left out can be what they miss.
        const recovered = recoverParse(text, parse, parseResult);
        if (!recovered) return;
        try {
          const read = readBy(textDocument.uri);
          const program = getSourceImports(recovered.module, true).length > 0 ? await programOf(textDocument.uri, recovered.text, undefined, read) : null;
          if (generations.get(textDocument.uri) !== generation) return;
          const check = program?.checkResult ?? typecheck(recovered.module, { source: recovered.text });
          const module = check.module;
          const meta = buildMeta(module, recovered.text, { srcPath: textDocument.uri, ...program, checkResult: check });
          // Checked on its own, a module that imports what it cannot know lists no
          // errors (see TypeCheckResult.partial): nothing would say what depends on what
          // was left out.
          if (check.partial) return;
          // Where the checker found errors here, and the calls here that asked
          // for an instance in which it found one
          const offsetOf = (pos: string) => {
            const [line, character] = pos.split(':').map(Number);
            return textDocument.offsetAt({ line, character });
          };
          const errors = (meta.errors ?? []).flatMap((error) => [error.pos, ...(error.notes ?? []).filter((note) => !note.path).map((note) => note.pos)]);
          const distrusted = untrusted(module, text, recovered.leftOut, errors.map(offsetOf), BUILTIN_NAMES);
          if (!distrusted) return;
          analysisCache.set(textDocument.uri, {
            text,
            meta,
            module,
            check,
            sources: program?.sources,
            aliases: program?.aliases,
            recovered: { leftOut: recovered.leftOut, untrusted: distrusted, unseenNames: namesIn(text, [...recovered.leftOut, ...distrusted]) },
          });
        } catch {
          // Nothing to answer from
        }
        return;
      }

      // Build meta info (includes type checking)
      let meta: MetaOutput;
      let module = parseResult.module;
      let sources: Map<string, string> | undefined;
    let aliases: ReadonlyMap<string, string> | undefined;
      let check: TypeCheckResult;
      try {
        // A document with no source import is checked at once, as it always was.
        const read = readBy(textDocument.uri);
        const program = getSourceImports(parseResult.module, true).length > 0 ? await programOf(textDocument.uri, text, undefined, read) : null;
        // Changed while its program was read: the newer text is checked.
        if (generations.get(textDocument.uri) !== generation) return;
        if (program) module = program.module;
        sources = program?.sources;
        aliases = program?.aliases;
        check = program?.checkResult ?? typecheck(module, { source: text });
        module = check.module;
        meta = buildMeta(module, text, { srcPath: textDocument.uri, ...program, checkResult: check });
      } catch (e) {
        // Never crash on partially written code — show the error as a diagnostic
        diagnostics.push({
          severity: DiagnosticSeverity.Error,
          range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } },
          message: `Internal compiler error: ${e instanceof Error ? e.message : String(e)}`,
          source: 'encantis',
        });
        connection.sendDiagnostics({ uri: textDocument.uri, diagnostics });
        return;
      }

      const analysis = { text, meta, module, check, sources, aliases };
      analysisCache.set(textDocument.uri, analysis);
      lastParsed.set(textDocument.uri, analysis);

      // Convert meta errors and warnings to diagnostics
      const tokenLen = (line: number, col: number): number => {
        const lines = text.split('\n');
        if (line >= lines.length) return 1;
        const rest = lines[line].slice(col);
        const m = rest.match(/^[a-zA-Z_][a-zA-Z0-9_]*/);
        return m ? m[0].length : Math.max(1, rest.match(/^\S+/)?.[0]?.length ?? 1);
      };

      // A place in another file, whose text is not at hand here
      const rangeIn = (pos: string) => {
        const [line, col] = pos.split(':').map(Number);
        return { start: { line, character: col }, end: { line, character: col + 1 } };
      };
      const rangeAt = (pos: string) => {
        const [line, col] = pos.split(':').map(Number);
        return {
          start: { line, character: col },
          end: { line, character: col + tokenLen(line, col) },
        };
      };
      // An error inside an instance of a generic is shown with the calls that
      // asked for the instance.
      const related = (notes: MetaError['notes']) =>
        notes && notes.length > 0
          ? {
              relatedInformation: notes.map(note => ({
                location: note.path ? { uri: uriFor(note.path, textDocument.uri), range: rangeIn(note.pos) } : { uri: textDocument.uri, range: rangeAt(note.pos) },
                message: note.message,
              })),
            }
          : {};

      if (meta.errors) {
        for (const error of meta.errors) {
          diagnostics.push({
            severity: DiagnosticSeverity.Error,
            range: rangeAt(error.pos),
            message: error.message,
            source: 'encantis',
            ...related(error.notes),
          });
        }
      }
      if (meta.warnings) {
        for (const warning of meta.warnings) {
          const isUnused = warning.message.includes('is never used');
          diagnostics.push({
            severity: DiagnosticSeverity.Warning,
            range: rangeAt(warning.pos),
            message: warning.message,
            source: 'encantis',
            ...(isUnused ? { tags: [DiagnosticTag.Unnecessary] } : {}),
            ...related(warning.notes),
          });
        }
      }

      connection.sendDiagnostics({ uri: textDocument.uri, diagnostics });
    } finally {
      if (--check.count === 0) {
        checking.delete(textDocument.uri);
        check.resolve();
      }
    }
  }

  function offsetToRange(text: string, start: number, end: number) {
    const startPos = offsetToPosition(text, start);
    const endPos = offsetToPosition(text, end);
    return {
      start: { line: startPos.line, character: startPos.character },
      end: { line: endPos.line, character: endPos.character },
    };
  }

  function offsetToPosition(text: string, offset: number): { line: number; character: number } {
    let line = 0;
    let lastNewline = -1;
    for (let i = 0; i < offset && i < text.length; i++) {
      if (text[i] === '\n') {
        line++;
        lastNewline = i;
      }
    }
    return { line, character: offset - lastNewline - 1 };
  }

  // -----------------------------------------------------------------------------
  // Hover Provider
  // -----------------------------------------------------------------------------

  connection.onHover(whenChecked((params: TextDocumentPositionParams): Hover | null => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;

    const text = document.getText();
    const wordInfo = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!wordInfo) return null;

    const { word } = wordInfo;

    // Where a break or continue goes
    const branches = branchesAt(params);
    const goes = branches && branchHoverAt(branches.module, text, branches.offset);
    if (goes) {
      return { contents: { kind: MarkupKind.Markdown, value: goes }, range: { start: offsetToPosition(text, wordInfo.start), end: offsetToPosition(text, wordInfo.end) } };
    }

    // Check if this is a type punning context (preceded by a dot)
    const isTypePunContext = wordInfo.start > 0 && text[wordInfo.start - 1] === '.';

    // A literal that goes on over lines ends where its word does
    const multiline = word.includes('\n');
    // Helper to create hover range - uses exprStart if available for full expression highlight
    const makeHoverRange = (
      startPos: { line: number; character: number },
      len: number,
      exprStart?: number
    ) => ({
      start: { line: startPos.line, character: exprStart ?? startPos.character },
      end: multiline ? offsetToPosition(text, wordInfo.end) : { line: startPos.line, character: startPos.character + len },
    });

    // Look up hint from meta FIRST (handles type punning and other resolved
    // types), in an analysis of the text as it is now that sees this name
    const cached = analysisOf(params.textDocument.uri, text);
    const known = cached !== null && answersAt(cached, wordInfo.start);
    if (cached && known) {
      const { meta } = cached;
      // Meta uses "line:col" keys (0-indexed) - use word start position, not hover position
      const wordStartPos = offsetToPosition(text, wordInfo.start);
      const key = `${wordStartPos.line}:${wordStartPos.character}`;
      const conversion = CONVERSIONS.get(word);
      if (conversion && !pieceAt(text, wordInfo.start)) {
        return { contents: { kind: MarkupKind.Markdown, value: conversion }, range: makeHoverRange(wordStartPos, word.length) };
      }
      const hint = meta.hints[key];

      if (hint) {
        const typeStr = meta.types[hint.type]?.type ?? 'unknown';
        const symbol = hint.symbol !== undefined ? meta.symbols[hint.symbol] : null;
        const range = makeHoverRange(wordStartPos, hint.len, hint.exprStart);

        if (symbol) {
          if (!answersFor(cached, document, symbol)) return null;
          // A refused value (a name of a refused pattern, a variable given a
          // refused operator's result) has no type to show: its name alone.
          // (a variable's type as its inlay hint shows it, by the names of
          // its types: let p: Point)
          const [defLine, defCharacter] = symbol.def.split(':').map(Number);
          const named = symbol.kind === 'local' || symbol.kind === 'global' || symbol.kind === 'data' ? bindingShown(cached.check, cached.module, document.offsetAt({ line: defLine, character: defCharacter })) : null;
          const display = symbol.refused ? refusedDisplay(symbol) : named ? formatSymbolDisplay(shownValue(cached, symbol), named) : formatLine(formatSymbolDisplay(shownValue(cached, symbol), typeStr));
          let value = `\`\`\`encantis\n${display}\n\`\`\``;
          value += hintDetails(hint, meta);
          value += nestedDetails(cached, wordInfo.start);
          if (symbol.doc) {
            value += `\n\n${symbol.doc}`;
          }
          return { contents: { kind: MarkupKind.Markdown, value }, range };
        }

        // A builtin, with the signature it has in this call
        if (hint.builtin) {
          const value = `\`\`\`encantis\n${builtinText(word, formatLine(typeStr))}\n\`\`\`${hintDetails(hint, meta)}\n\n${BUILTIN_DOCS[word]}`;
          return { contents: { kind: MarkupKind.Markdown, value }, range };
        }

        // Just type, no symbol - use expr if available for full context.
        // A literal's line breaks are shown as the escapes they stand for.
        let displayName = hint.expr ?? (multiline ? word.replace(/\r/g, '\\r').replace(/\n/g, '\\n') : word);
        // Wrap unquoted string values in quotes
        if (/^\[?]?u8$|^\*\[\d+]u8$/.test(typeStr) && !/^["'`[]/.test(displayName)) {
          displayName = `"${displayName}"`;
        }
        // Truncate long string literals (over 40 chars) for readability
        if (displayName.startsWith('"') && displayName.length > 40) {
          displayName = `${displayName.slice(0, 37)}..."`;
        }
        // A member (`p.q`, `xs.len`) is a field, not the variable it is of:
        // it is shown with no kind, and its type after a colon and a space,
        // as a declared name's
        // (A variant a pattern names is shown with its kind.)
        const shown = shownValue(cached, hint).value;
        const member = hint.expr?.includes('.') ?? false;
        const valued = shown ? ` = ${shown}` : '';
        const kindPrefix = hint.parentKind && !member ? `${kindToPrefix(hint.parentKind)} ` : '';
        const display = member ? `${displayName}: ${formatLine(typeStr)}${valued}` : formatLine(`${kindPrefix}${displayName}: ${typeStr}${valued}`);
        return {
          contents: {
            kind: MarkupKind.Markdown,
            value: `\`\`\`encantis\n${display}\n\`\`\`${hintDetails(hint, meta)}${nestedDetails(cached, wordInfo.start)}`,
          },
          range,
        };
      }

      // A name a generic function declares for itself (a parameter, a type
      // parameter, a local) has no hint: what it is depends on the instance.
      // It is that name all the same, before anything else spelled like it:
      // by name it would be shown as a global, a type or a builtin.
      if (genericDeclaring(cached.module, wordInfo.start, word)) return null;

      // A field of an enum's payload, where it is declared or named (a named
      // argument of a constructor, a part of a pattern by name), is shown
      // with its type.
      const payload = payloadFieldAt(params);
      if (payload) {
        const value = `\`\`\`encantis\n${formatLine(`${word}: ${typeToString(payload.found.field.type)}`)}\n\`\`\``;
        return { contents: { kind: MarkupKind.Markdown, value }, range: makeHoverRange(wordStartPos, word.length) };
      }

      // A field's name (`type Pt = (x: i32)`, `Pt(x: 1)`) is no name of the
      // module either, and by name it would be shown as a global spelled
      // like it. After a point it has a hint of its own.
      if (fieldNamedAt(cached.module, wordInfo.start)) return null;

      // A name of an enum left out declares nothing, and a variant whose
      // name an earlier declaration has is its own enum's, not the earlier
      // one's that has the name (see clashingVariantAt).
      if (leftOutNameAt(cached.module, cached.check, wordInfo.start)) return null;
      const clash = clashingVariantAt(cached.module, cached.check, wordInfo.start) && queryHover(text, cached.module, cached.check, wordInfo.start);
      if (clash) {
        const value = `\`\`\`encantis\n${formatLine(`variant ${clash.name}: ${clash.type} = ${clash.value}`)}\n\`\`\``;
        return { contents: { kind: MarkupKind.Markdown, value }, range: makeHoverRange(wordStartPos, word.length) };
      }

      // Fallback: look up by name in symbols. Only a name of the module is
      // found that way: a parameter or local is what the hint at its own
      // position says, and where there is none (in the body of a generic
      // function) a name alone would find some other function's. So is a
      // generic's type parameter or comptime parameter.
      // A name given for a comptime function parameter is a use of the
      // function it names, which lists it (apply(g, 1), g nested in a body).
      // What a test declares is seen in the test alone (12.4).
      const own: MetaSymbol['kind'][] = ['param', 'local', 'typeparam', 'comptime'];
      const inTest = (s: MetaSymbol) => {
        const [line, character] = s.def.split(':').map(Number);
        const at = document.offsetAt({ line, character });
        return cached.module.decls.some(d => d.kind === 'TestDecl' && d.span.start <= at && at < d.span.end);
      };
      const symbol = meta.symbols.find(s => s.name === word && s.refs.includes(key)) ?? meta.symbols.find(s => s.name === word && !own.includes(s.kind) && !inTest(s));
      if (symbol && answersFor(cached, document, symbol)) {
        const typeStr = meta.types[symbol.type]?.type ?? 'unknown';
        const display = formatLine(formatSymbolDisplay(shownValue(cached, symbol), typeStr));
        let value = `\`\`\`encantis\n${display}\n\`\`\``;
        value += nestedDetails(cached, wordInfo.start);
        if (symbol.doc) {
          value += `\n\n${symbol.doc}`;
        }
        // Use word bounds for symbol lookup fallback
        const range = makeHoverRange(wordStartPos, word.length);
        return { contents: { kind: MarkupKind.Markdown, value }, range };
      }
    }

    // Fallback to builtin/type docs (but NOT for type punning - those need meta hints)
    if (!isTypePunContext) {
      const wordStartPos = offsetToPosition(text, wordInfo.start);
      const range = makeHoverRange(wordStartPos, word.length);

      // Check for builtin function signature first: only where an analysis
      // of the text as it is now has no other thing of the name (a function
      // or a local can take a builtin's name).
      const builtinSig = known && Object.hasOwn(BUILTINS, word) ? BUILTINS[word] : undefined;
      if (builtinSig) {
        const doc = BUILTIN_DOCS[word];
        const value = doc
          ? `\`\`\`encantis\n${builtinSig}\n\`\`\`\n\n${doc}`
          : `\`\`\`encantis\n${builtinSig}\n\`\`\``;
        return { contents: { kind: MarkupKind.Markdown, value }, range };
      }

      const doc = Object.hasOwn(TYPE_DOCS, word) ? TYPE_DOCS[word] : undefined;
      if (doc) {
        return { contents: { kind: MarkupKind.Markdown, value: doc }, range };
      }
    }

    return null;
  }));

  // -----------------------------------------------------------------------------
  // Definition and References
  // -----------------------------------------------------------------------------

  // The do or loop that a break or continue, the keyword of a do or loop, or
  // a label at a position is about, with the branches that go to it, found
  // in the parsed module's branches (see branchGroupAt); and what a break or
  // continue there does, for its hover. A text that has no analysis is
  // parsed for a keyword of a branch or a loop only.
  const BRANCH_WORDS = new Set(['break', 'continue', 'do', 'loop', 'while', 'for']);
  function branchesAt(params: TextDocumentPositionParams): { text: string; offset: number; module: Module } | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const offset = document.offsetAt(params.position);
    const word = getWordAtOffset(text, offset);
    if (!word || !/^[a-z]\w*$/.test(word.word) || pieceAt(text, word.start)) return null;
    const module = analysisOf(params.textDocument.uri, text)?.module ?? (BRANCH_WORDS.has(word.word) ? parse(text).module : null);
    return module ? { text, offset, module } : null;
  }
  function branchGroup(params: TextDocumentPositionParams): BranchGroup | null {
    const found = branchesAt(params);
    return found && branchGroupAt(found.module, found.offset);
  }

  // The symbol a name at a position is, as its hint says: where it is defined
  // and where it is used, as the checker recorded them. A call in a
  // generic's body is a use of the functions its instances call. Only an
  // analysis of the text as it is now answers (while the text does not
  // parse, with what is broken left out, where it can: see answersAt).
  function symbolAt(params: TextDocumentPositionParams): { symbol: MetaSymbol; uri: string; analysis: Analysis } | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const cached = analysisOf(params.textDocument.uri, text);
    if (!cached) return null;
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!word || !answersAt(cached, word.start)) return null;
    const at = offsetToPosition(text, word.start);
    const key = `${at.line}:${at.character}`;
    const hint = cached.meta.hints[key];
    // A name given for a comptime function parameter has no hint of its
    // own: it is a use of the function it names (apply(g, 1)).
    const symbol = hint?.symbol !== undefined ? cached.meta.symbols[hint.symbol] : hint ? undefined : cached.meta.symbols.find((s) => s.name === word.word && s.refs.includes(key));
    return symbol && answersFor(cached, document, symbol) ? { symbol, uri: params.textDocument.uri, analysis: cached } : null;
  }

  // Where a symbol is declared, and then its uses: a named result's are also
  // those of the field it is, where a caller names it
  function placesOf({ symbol, uri, analysis }: NonNullable<ReturnType<typeof symbolAt>>): Location[] {
    const def = locationOf(uri, symbol, symbol.def);
    const defined = offsetAt(analysis.text, def.range.start);
    const result = symbol.kind === 'local' || symbol.kind === 'param' ? resultReferences(analysis.module, analysis.check, defined) : null;
    if (!result) return [def, ...symbol.refs.map((key) => locationOf(uri, symbol, key))];
    const uses = result.filter((at) => at !== defined && answersAt(analysis, at));
    return [def, ...locationsOf(uri, analysis.text, uses.map((at) => ({ at, length: symbol.name.length })))];
  }

  function locationOf(uri: string, symbol: MetaSymbol, key: string): Location {
    const [line, character] = key.split(':').map(Number);
    return { uri, range: { start: { line, character }, end: { line, character: character + symbol.name.length } } };
  }

  // On an import of another source file, at the name it is exported by or
  // the name it is given here: where the other file declares what it
  // exports. (A use of the name is defined at its import, the first step.)
  function exportAt(params: TextDocumentPositionParams): Location | null {
    const document = documents.get(params.textDocument.uri);
    const path = pathFor(params.textDocument.uri);
    if (!document || !path) return null;
    const text = document.getText();
    const analysis = analysisOf(params.textDocument.uri, text);
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!analysis || !word || !answersAt(analysis, word.start)) return null;
    const found = importItemAt(analysis.module, word.start);
    if (!found) return null;
    const { decl, item } = found;
    const local = importedLocal(item.item);
    const onName = word.start === item.span.start;
    const onLocal = local !== null && word.start === (importedAlone(item) ? item.item.span.start : item.item.kind === 'TypeDecl' ? item.item.ident.span.start : nameAfter(text, local, item.item.span.start));
    if (!onName && !onLocal) return null;
    const target = resolveModulePath(decl.module, path, analysis.aliases);
    const open = documentAt(target, params.textDocument.uri);
    const source = open?.getText() ?? analysis.sources?.get(target);
    if (source === undefined) return null;
    const module = parse(source, { filePath: target }).module;
    const at = module && exportedAt(module, source, item.name);
    if (!at) return null;
    const start = offsetToPosition(source, at.offset);
    return { uri: open?.uri ?? uriFor(target, params.textDocument.uri), range: { start, end: { line: start.line, character: start.character + at.length } } };
  }

  // The field of an enum's payload a name at a position declares or names,
  // where it is declared and where it is named (see payloadFieldNamed). It
  // is no symbol of the module: a struct's fields, which have no such
  // answer, are not either.
  function payloadFieldAt(params: TextDocumentPositionParams): { found: NonNullable<ReturnType<typeof payloadFieldNamed>>; length: number; uri: string; analysis: Analysis } | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const cached = analysisOf(params.textDocument.uri, text);
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!cached || !word || !answersAt(cached, word.start)) return null;
    const found = payloadFieldNamed(cached.module, cached.check, word.start);
    if (!found || !answersAt(cached, found.declared)) return null;
    return { found, length: word.end - word.start, uri: params.textDocument.uri, analysis: cached };
  }

  // A variant of the document's own enum whose name an earlier declaration
  // has, at its declaration or a pattern that names it (see
  // clashingVariantAt): no symbol of the module, as its name is the earlier
  // one's, but a variant of its enum all the same.
  function clashAt(params: TextDocumentPositionParams): { found: { declared: number; uses: number[] }; length: number; uri: string; analysis: Analysis } | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const cached = analysisOf(params.textDocument.uri, text);
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!cached || !word || !answersAt(cached, word.start)) return null;
    const found = clashingVariantAt(cached.module, cached.check, word.start);
    if (!found || !answersAt(cached, found.declared)) return null;
    return { found: { declared: found.declared, uses: [found.declared, ...found.uses] }, length: word.end - word.start, uri: params.textDocument.uri, analysis: cached };
  }

  function rangeAt(text: string, offset: number, length: number): Range {
    return { start: offsetToPosition(text, offset), end: offsetToPosition(text, offset + length) };
  }

  // Many places of one text
  function locationsOf(uri: string, text: string, places: { at: number; length: number }[]): Location[] {
    const document = TextDocument.create(uri, 'encantis', 0, text);
    return places.map(({ at, length }) => ({ uri, range: { start: document.positionAt(at), end: document.positionAt(at + length) } }));
  }

  connection.onDefinition(whenChecked((params: TextDocumentPositionParams): Location | null => {
    const exported = exportAt(params);
    if (exported) return exported;
    const branches = branchesAt(params);
    const label = branches && labelAt(branches.module, branches.offset);
    if (label) return { uri: params.textDocument.uri, range: rangeAt(branches.text, label.declared, label.name.length) };
    const found = symbolAt(params);
    if (found) return locationOf(found.uri, found.symbol, found.symbol.def);
    const field = payloadFieldAt(params) ?? clashAt(params);
    if (field) return { uri: field.uri, range: rangeAt(field.analysis.text, field.found.declared, field.length) };
    return structFieldAt(params) ?? importedFileAt(params);
  }));

  // Where the struct field a name at a position names is declared, in this
  // file or the one that declares the struct (see fieldDeclared)
  function structFieldAt(params: TextDocumentPositionParams): Location | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const analysis = analysisOf(params.textDocument.uri, text);
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!analysis || !word || !answersAt(analysis, word.start)) return null;
    const declared = fieldDeclared(analysis.check, word.start);
    return declared && declaredPlace(params.textDocument.uri, analysis, declared, word.end - word.start);
  }

  // Where a field is declared, in a document or a file of its program
  function declaredPlace(uri: string, analysis: Analysis, { file, offset }: { file: string | null; offset: number }, length: number): Location | null {
    if (file === null) return { uri, range: rangeAt(analysis.text, offset, length) };
    const open = documentAt(file, uri);
    const source = open?.getText() ?? analysis.sources?.get(file);
    return source === undefined ? null : { uri: open?.uri ?? uriFor(file, uri), range: rangeAt(source, offset, length) };
  }

  // What is no symbol of the module, at a position that declares or names
  // it, for its references: a field of a struct or an enum's payload, or a
  // variant whose name is an earlier declaration's (clashAt). `own` is where
  // this document declares it, `elsewhere` where another file does.
  function memberAt(params: TextDocumentPositionParams): { own: number[]; elsewhere: Location[]; uses: number[]; length: number; analysis: Analysis } | null {
    const { uri } = params.textDocument;
    const document = documents.get(uri);
    const analysis = document && analysisOf(uri, document.getText());
    const word = analysis && wordAt(params.textDocument.uri, analysis.text, document.offsetAt(params.position));
    if (!word || !answersAt(analysis, word.start)) return null;
    const length = word.end - word.start;
    const clash = clashAt(params);
    const found = clash ? { declared: [{ file: null, offset: clash.found.declared }], uses: clash.found.uses } : fieldReferences(analysis.module, analysis.check, word.start);
    if (!found || analysis.recovered?.unseenNames.has(word.word)) return null;
    const own = found.declared.filter((d) => d.file === null).map((d) => d.offset);
    if (!own.every((at) => answersAt(analysis, at))) return null;
    const elsewhere = found.declared.filter((d) => d.file !== null).flatMap((d) => declaredPlace(uri, analysis, d, length) ?? []);
    return { own, elsewhere, uses: found.uses.filter((at) => answersAt(analysis, at)), length, analysis };
  }

  // The file an import's path names, where the position is in the path
  function importedFileAt(params: TextDocumentPositionParams): Location | null {
    const document = documents.get(params.textDocument.uri);
    const path = pathFor(params.textDocument.uri);
    if (!document || !path) return null;
    const text = document.getText();
    const module = analysisOf(params.textDocument.uri, text)?.module ?? parse(text).module;
    const offset = document.offsetAt(params.position);
    for (const decl of module ? getSourceImports(module, true) : []) {
      const open = text.indexOf('"', decl.span.start);
      const close = open < 0 ? -1 : text.indexOf('"', open + 1);
      if (close < 0 || text.slice(open + 1, close) !== decl.module || offset <= open || offset > close) continue;
      const target = resolveModulePath(decl.module, path);
      const uri = documentAt(target, params.textDocument.uri)?.uri ?? uriFor(target, params.textDocument.uri);
      return { uri, range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } } };
    }
    return null;
  }

  // ---------------------------------------------------------------------------
  // Completion and signature help
  // ---------------------------------------------------------------------------

  // The analyses to complete from: of the text as it is, where there is one,
  // and of the text when it last parsed
  function sourcesOf(uri: string, text: string) {
    const current = analysisOf(uri, text);
    return { current, parsed: lastParsed.get(uri) ?? null, answers: (offset: number) => current !== null && answersAt(current, offset) };
  }

  connection.onCompletion((params: CompletionParams): CompletionItem[] => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return [];
    const text = document.getText();
    const { current, parsed, answers } = sourcesOf(params.textDocument.uri, text);
    return complete(text, document.offsetAt(params.position), current, parsed, answers);
  });

  connection.onSignatureHelp(whenChecked((params: SignatureHelpParams): SignatureHelp | null => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const { current, parsed, answers } = sourcesOf(params.textDocument.uri, text);
    return signatureHelp(text, document.offsetAt(params.position), current, parsed, answers);
  }));

  // ---------------------------------------------------------------------------
  // Rename
  // ---------------------------------------------------------------------------

  const refuse = (message: string) => new ResponseError(LSPErrorCodes.RequestFailed, message);

  // What renaming the name at a place renames, in an analysis of the text as
  // it is now, or null where no name of the module's is there to rename
  function renamePlan(params: TextDocumentPositionParams): { plan: RenamePlan; analysis: Analysis; document: TextDocument; start: number } | null {
    const document = documents.get(params.textDocument.uri);
    if (!document) return null;
    const text = document.getText();
    const word = wordAt(params.textDocument.uri, text, document.offsetAt(params.position));
    if (!word || !/^[A-Za-z_]/.test(word.word)) return null;
    const analysis = analysisOf(params.textDocument.uri, text);
    if (!analysis) throw refuse('The file is still being checked: try again in a moment');
    if (!answersAt(analysis, word.start)) throw refuse(`'${word.word}' is in a declaration that does not parse yet`);
    const planned = planRename(text, analysis.module, analysis.check, word.start);
    if (!planned) return null;
    if ('refused' in planned) throw refuse(planned.refused);
    if (planned.alone) throw refuse(renamedAlone(planned.name, planned.alone));
    if (analysis.recovered?.unseenNames.has(planned.name)) throw refuse(`'${planned.name}' is also written where the text does not parse yet`);
    return { plan: planned, analysis, document, start: word.start };
  }

  // Why the renamed text would not mean what the text does, or null: it adds
  // an error, or the new name is not, at each place, what the old one was
  // (another name of that spelling is seen there instead, or hides it).
  // `alone`: the analysis is of the text on its own, not in its program.
  // `instead`: the renamed texts of other files (see programOf). `places`:
  // whether the places are checked here (a field's are, across files, by
  // fieldRenamed).
  async function renameProblem(uri: string, analysis: Pick<Analysis, 'check'>, renamed: { text: string; places: number[]; edits: TextEdit[] }, name: string, oldName: string, alone = false, instead?: ReadonlyMap<string, string>, places = true): Promise<string | null> {
    const parsed = parse(renamed.text);
    let module = parsed.module ?? recoverParse(renamed.text, parse, parsed)?.module;
    if (!module) return 'the renamed text does not parse';
    const program = !alone && parsed.module && getSourceImports(module, true).length > 0 ? await programOf(uri, renamed.text, instead) : null;
    if (program) module = program.module;
    const check = program?.checkResult ?? typecheck(module, { source: renamed.text });
    module = check.module;
    // An error the program has already may say where something is (`first
    // declared at 1:15`), which the rename moves, or name what is renamed:
    // it is the same error where it is said at the same place, the rename's
    // edits taken back. One said at another place is new, though its message
    // with the old name is one the program has (`'total' is already
    // declared` at another declaration, for the one renamed to `total`).
    // The names are put back either way: the new name may be another's in
    // the message as well (`argument 1 of 'n' ...: n is a comptime value
    // parameter`, for `idf` renamed to its parameter's name).
    const named = (n: string) => new RegExp(`(?<!\\w)${n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?!\\w)`, 'g');
    const renamedName = named(name);
    const oldNamed = named(oldName);
    const said = (offset: number, message: string) => `${offset} ${withoutPlaces(message)}`;
    const before = new Set(analysis.check.errors.flatMap((e) => [said(e.offset, e.message), said(e.offset, e.message.replace(oldNamed, name))]));
    const added = check.errors.filter((e) => {
      const at = offsetBeforeEdits(renamed.edits, e.offset);
      return !before.has(said(at, e.message)) && !before.has(said(at, e.message.replace(renamedName, oldName)));
    });
    if (check.errors.length > analysis.check.errors.length || added.length > 0) {
      return `renamed to '${name}', the program would not check: ${added[0]?.message ?? check.errors[0]?.message}`;
    }
    const found = places && renamed.places.length > 0 ? rename(renamed.text, module, check, renamed.places[0]) : null;
    if (places && (found?.locations ?? []).map((l) => l.offset).sort((a, b) => a - b).join() !== renamed.places.join()) {
      return `'${name}' is a name here already: renamed to it, some of its uses would mean another thing`;
    }
    return null;
  }

  // Why the renamed text of a document would break another module of the
  // workspace, or null: a program that holds the document, checked with the
  // renamed text in its place, has an error it does not have now. A field is
  // named by the modules that import its struct or the function whose results
  // it is, also where none of them writes its name: a value of the struct given
  // to another struct of those fields needs them all. A module that may hold
  // the document and cannot be checked is a reason too: one that cannot be
  // read, one that does not parse and imports it (as far as it parses), one
  // that imports it whose program does not load. The files are listed afresh;
  // where they cannot all be, that is said, as nothing could be checked.
  // `edited`: the renamed text of each file the rename edits, by its file
  // (fileOf), the document's among them; `listed`: the workspace's files,
  // where they are listed already.
  async function dependentProblem(uri: string, edited: ReadonlyMap<string, string>, name: string, listed?: string[]): Promise<string | null> {
    const own = pathFor(uri);
    if (!own) return null;
    const file = (path: string) => path.replace(/^.*[\\/]/, '');
    const isEdited = (path: string, near: string) => edited.has(fileOf(uriFor(path, near)));
    const editedNames = [...edited.keys()].map((f) => file(pathFor(f) ?? f).replace(/\.ents$/, '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    // A path that names this file: its own, or for a file of this
    // computer's, one with the same real path (an import through a link,
    // which a program reads first)
    const ownReal = uri.startsWith('file:') ? realPathOf(own) ?? own : null;
    const isOwn = (path: string) => path === own || (ownReal !== null && (realPathOf(path) ?? path) === ownReal);
    const holdsOwn = (sources: ReadonlyMap<string, string> | undefined) => [...(sources?.keys() ?? [])].find(isOwn);
    const holdsEdited = (sources: ReadonlyMap<string, string> | undefined, near: string) => [...(sources?.keys() ?? [])].some((p) => isEdited(p, near));
    const others = new Set([...documents.all().map((d) => d.uri), ...(listed ?? (await workspaceFiles(true)))]);
    for (const other of others) {
      const path = pathFor(other);
      if (!path || isOwn(path) || !sameFileSystem(other, uri)) continue;
      const text = await textOf(other);
      if (text === null) return `${path} could not be read, so whether it uses this module could not be checked`;
      // The module as far as it parses: its source imports, a test's
      // included, say whether it can hold this one
      const parsed = parse(text);
      const recovered = parsed.module ? null : recoverParse(text, parse, parsed);
      const module = parsed.module ?? recovered?.module;
      if (!module) {
        // Nothing of it parses: whether it imports this module is not known
        if (editedNames.some((n) => new RegExp(`"[^"]*\\b${n}(?:\\.ents)?"`).test(text))) {
          return `${file(path)} may use this module and does not parse, so it could not be checked`;
        }
        continue;
      }
      const imports = getSourceImports(module, true);
      const direct = imports.some((decl) => isEdited(resolveModulePath(decl.module, path), other));
      if (recovered) {
        // What recovery left out may import it too: a test whose brace is not
        // closed yet, an import being written. Its imports are read from the
        // text left out, and a module one of them names holds it where that
        // module's program does.
        const omitted = recovered.leftOut.flatMap((span) => importedIn(text.slice(span.start, span.end))).map((spec) => resolveModulePath(spec, path));
        let holds = direct || omitted.some((p) => isEdited(p, other)) || (imports.length > 0 && holdsEdited((await programOf(other, recovered.text))?.sources, other));
        for (const dep of omitted) {
          if (holds) break;
          const depText = await textOf(uriFor(dep, other));
          holds = depText !== null && holdsEdited((await programOf(uriFor(dep, other), depText))?.sources, other);
        }
        if (holds) return `${file(path)}, which uses this module, does not parse yet, so it could not be checked`;
        continue;
      }
      const renamedHere = edited.get(fileOf(other));
      if (imports.length === 0 && renamedHere === undefined) continue;
      const now = await programOf(other, text);
      if (!now) {
        if (direct) return `${file(path)}, which imports this module, could not be checked: its program does not load`;
        continue;
      }
      // The renamed texts in place of the files'
      if (!holdsEdited(now.sources, other)) continue;
      const then = await programOf(other, renamedHere ?? text, edited);
      const errors = (program: ProgramCheckResult) => [...program.results.values()].flatMap((r) => r.errors.map((e) => e.message));
      const before = errors(now.program).map(withoutPlaces);
      const after = then ? errors(then.program) : ['the renamed program does not load'];
      const added = after.filter((message) => !before.includes(withoutPlaces(message)));
      if (after.length > before.length || added.length > 0) {
        return `renamed to '${name}', ${file(path)}${holdsOwn(now.sources) !== undefined ? ', which uses this module,' : ''} would not check: ${added[0] ?? after[0]}`;
      }
    }
    return null;
  }

  connection.onPrepareRename(whenChecked((params: PrepareRenameParams) => {
    const found = renamePlan(params);
    if (!found) return null;
    const { plan, document, start } = found;
    return { range: { start: document.positionAt(start), end: document.positionAt(start + plan.name.length) }, placeholder: plan.name };
  }));

  // The edits are made of the text the plan was made of, at its version: the
  // document can change while the rename is checked, which awaits other
  // files. An edit of a document that changed meanwhile is refused, and a
  // client that can be told the version is.
  connection.onRenameRequest(whenChecked(async (params: RenameParams): Promise<WorkspaceEdit | null> => {
    const found = renamePlan(params);
    if (!found) return null;
    const { plan, analysis, document } = found;
    const { uri } = params.textDocument;
    const version = document.version;
    const why = refusedName(plan.name, params.newName);
    if (why) throw refuse(why);
    if (params.newName === plan.name) return { changes: {} };
    const listed = (): Promise<string[]> => workspaceFiles(true).catch((e: unknown) => {
      throw refuse(`the workspace's files could not all be listed, so the modules that use this one could not be checked: ${(e as Error)?.message ?? e}`);
    });
    const editsOf = (text: string, renamed: ReturnType<typeof applyRename>) => {
      const at = (offset: number) => offsetToPosition(text, offset);
      return renamed.edits.map((e) => ({ range: { start: at(e.start), end: at(e.end) }, newText: e.newText }));
    };
    let changes: TextDocumentEdit[];
    if (plan.declared !== null) {
      // A field: in every file that names it, each checked with the others renamed
      const uris = await listed();
      const files = await fieldRenamed(uri, analysis, plan, params.newName, uris);
      if ('refused' in files) throw refuse(files.refused);
      const edited = new Map(files.map((f) => [fileOf(f.uri), f.renamed.text]));
      const elsewhere = await dependentProblem(uri, edited, params.newName, uris);
      if (elsewhere) throw refuse(elsewhere);
      changes = files.map((f) => ({ textDocument: { uri: f.uri, version: f.version }, edits: editsOf(f.text, f.renamed) }));
    } else {
      const renamed = applyRename(analysis.text, plan, params.newName);
      const problem = await renameProblem(uri, analysis, renamed, params.newName, plan.name);
      if (problem) throw refuse(problem);
      // A variant is named by a pattern on a value of its enum that another
      // module takes apart: also one whose name an earlier declaration has,
      // which is no symbol of the module (clashingVariantAt)
      const importers = await importersRenamed(uri, found.start, plan.name, params.newName, renamed.text);
      if (analysis.check.symbols.get(plan.name)?.kind === 'variant' || clashingVariantAt(analysis.module, analysis.check, found.start) !== null) {
        const edited = new Map([[fileOf(uri), renamed.text], ...importers.map(({ change, text }) => [fileOf(change.textDocument.uri), text] as const)]);
        const elsewhere = await dependentProblem(uri, edited, params.newName, await listed());
        if (elsewhere) throw refuse(elsewhere);
      }
      changes = [{ textDocument: { uri, version: version as number | null }, edits: editsOf(analysis.text, renamed) }, ...importers.map(({ change }) => change)];
    }
    if (documents.get(uri)?.version !== version) throw refuse('The file changed while the rename was checked: try again');
    if (changes.some(({ textDocument: t }) => (documents.get(t.uri)?.version ?? null) !== t.version)) throw refuse('A file changed while the rename was checked: try again');
    return versionedEdits ? { documentChanges: changes } : { changes: Object.fromEntries(changes.map((c) => [c.textDocument.uri, c.edits])) };
  }));

  // What can be written instead, where an error or a warning says (Fix), for
  // those the range asked for touches. An editor asks again as the text
  // changes, so the edits are of the text as it is.
  connection.onCodeAction(whenChecked((params: CodeActionParams): CodeAction[] => {
    const { uri } = params.textDocument;
    const document = documents.get(uri);
    const analysis = document && analysisOf(uri, document.getText());
    if (!analysis || analysis.recovered || (params.context.only && !params.context.only.includes(CodeActionKind.QuickFix))) return [];
    const [from, to] = [document.offsetAt(params.range.start), document.offsetAt(params.range.end)];
    return [...analysis.check.errors, ...analysis.check.warnings].flatMap((said) => {
      const fixes = said.fixes ?? [];
      const end = Math.max(said.offset, ...fixes.flatMap((fix) => fix.edits.map((e) => e.end)));
      if (from > end || to < said.offset) return [];
      const diagnostics = params.context.diagnostics.filter((d) => d.message === said.message && document.offsetAt(d.range.start) === said.offset);
      return fixes.map((fix, i): CodeAction => {
        const edits = fix.edits.map((e) => ({ range: { start: document.positionAt(e.start), end: document.positionAt(e.end) }, newText: e.text }));
        return {
          title: fix.title,
          kind: CodeActionKind.QuickFix,
          diagnostics,
          ...(i === 0 ? { isPreferred: true } : {}),
          edit: versionedEdits ? { documentChanges: [{ textDocument: { uri, version: document.version }, edits }] } : { changes: { [uri]: edits } },
        };
      });
    });
  }));

  // A field renamed in every file that names it (fieldsTo), each with the text
  // and the version of its document it was planned from, or why not: a file of
  // them would mean something else, or check where it does not now (the
  // others are dependentProblem's). The places are checked across the files:
  // renamed, the field's name is where the field is, and nowhere else.
  async function fieldRenamed(uri: string, analysis: Analysis, plan: RenamePlan, newName: string, listed: string[]): Promise<{ uri: string; text: string; version: number | null; renamed: ReturnType<typeof applyRename> }[] | { refused: string }> {
    const read = reader();
    const files: Files = { ...filesBy(read), list: async () => [...new Set([...documents.all().map((d) => d.uri), ...listed])] };
    const declared = (plan.declared ?? []).map((d) => ({ uri: d.file === null ? uri : documentAt(d.file, uri)?.uri ?? uriFor(d.file, uri), offset: d.offset }));
    const { found } = await fieldsTo(files, declared, plan.name);
    const own = found.find((f) => fileOf(f.uri) === fileOf(uri));
    if (own && own.text !== analysis.text) return { refused: 'The file changed while the rename was checked: try again' };
    const planned = [{ uri, text: analysis.text, plan: own ? planOfField(plan.name, own.places) : plan, declared: own?.declared ?? [] }, ...found.filter((f) => f !== own).map((f) => ({ uri: f.uri, text: f.text, plan: planOfField(plan.name, f.places), declared: f.declared }))];
    const renamed = planned.map((p) => ({ ...p, version: documents.get(p.uri)?.version ?? null, renamed: applyRename(p.text, p.plan, newName) }));
    const edited = new Map(renamed.map((r) => [fileOf(r.uri), r.renamed.text]));
    const problem = await renameProblem(uri, analysis, renamed[0].renamed, newName, plan.name, false, edited, !own);
    if (problem) return { refused: problem };
    if (own) {
      // Where each declaration is once renamed: after the edits before it
      const moved = (edits: TextEdit[], offset: number) => offset + edits.filter((e) => e.start < offset).reduce((n, e) => n + e.newText.length - (e.end - e.start), 0);
      const after: Files = { ...files, read: async (u) => edited.get(fileOf(u)) ?? read(u), fields: (u) => fieldsIn(u, async (v) => edited.get(fileOf(v)) ?? read(v), edited) };
      const then = await fieldsTo(after, renamed.flatMap((r) => r.declared.map((offset) => ({ uri: r.uri, offset: moved(r.renamed.edits, offset) }))), newName);
      for (const f of then.found) {
        const was = renamed.find((r) => fileOf(r.uri) === fileOf(f.uri));
        if (was?.renamed.places.join() === f.places.map((l) => l.offset).join()) continue;
        const where = fileOf(f.uri) === fileOf(uri) ? '' : `, in ${decodeURIComponent(f.uri.replace(/^.*\//, ''))}`;
        return { refused: `'${newName}' is a name here already${where}: renamed to it, some of its uses would mean another thing` };
      }
    }
    for (const r of renamed) {
      const open = documents.get(r.uri);
      if (open && open.getText() !== r.text) return { refused: 'A file changed while the rename was checked: try again' };
    }
    return renamed;
  }

  // The edits of the files that import what is renamed in the file that
  // exports it, and name it the same: there it is renamed too. An importer
  // that gives it another name keeps that, and so does one where the new name
  // can't be had (it has another meaning there, or the file doesn't parse).
  // Each goes on working, as the name exported stays, and which ones keep
  // the old name is said. `own`: the text of the file, renamed.
  async function importersRenamed(uri: string, start: number, name: string, newName: string, own: string): Promise<{ change: TextDocumentEdit; text: string }[]> {
    const files = filesBy(reader());
    const renamed = (await files.shared(uri)).find((s) => s.uri === uri && (s.at === start || s.uses.includes(start)));
    if (!renamed) return [];
    const changes: { change: TextDocumentEdit; text: string }[] = [];
    const left: string[] = [];
    const stays: string[] = [];
    // A type or a variant is exported by its own name: each import of it
    // names it anew, after its own name there is renamed, where that is the
    // same, below
    const quotes = new Map((await exportedNameIn(files, renamed)).map(({ uri: other, text, at }) => [other, { text, at }]));
    for (const { uri: other, text, at: imported } of await sameNameIn(files, renamed)) {
      const document = documents.get(other);
      const analysis: Awaited<ReturnType<typeof closedAnalysis>> = document ? analysisOf(other, text) : await closedAnalysis(other, text);
      const plan = analysis && !analysis.recovered?.unseenNames.has(name) ? planRename(text, analysis.module, analysis.check, imported) : null;
      // A name imported alone is the name exported: it stays, but for a
      // type's or a variant's, whose place in the quotes is one of the plan's
      const edited = plan && !('refused' in plan) && (!plan.alone || renamed.byOwnName) ? applyRename(text, plan, newName, quotes.get(other)?.at) : null;
      // (a file that names it alone checks only with the file renamed)
      const instead = (plan && 'alone' in plan) || renamed.byOwnName ? new Map([[fileOf(uri), own]]) : undefined;
      if (!analysis || !edited || (await renameProblem(other, analysis, edited, newName, name, analysis.alone, instead))) {
        // (such an import of a type can't keep the old name here)
        const alone = plan !== null && 'alone' in plan;
        if (alone && renamed.byOwnName) throw refuse(`'${name}' can't be renamed to '${newName}': ${decodeURIComponent(other.replace(/^.*\//, ''))} imports it by its name alone, and can't have that name for it`);
        (alone ? stays : left).push(other.replace(/^.*\//, ''));
        continue;
      }
      const at = (offset: number) => offsetToPosition(text, offset);
      const edits = edited.edits.map((e) => ({ range: { start: at(e.start), end: at(e.end) }, newText: e.newText }));
      changes.push({ change: { textDocument: { uri: other, version: document?.version ?? null }, edits }, text: edited.text });
      quotes.delete(other);
    }
    for (const [other, { text, at }] of quotes) {
      const edits = at.map((start) => ({ range: rangeAt(text, start, name.length), newText: newName }));
      const renamedText = at.reduceRight((t, start) => t.slice(0, start) + newName + t.slice(start + renamed.exported.length), text);
      changes.push({ change: { textDocument: { uri: other, version: documents.get(other)?.version ?? null }, edits }, text: renamedText });
    }
    for (const [names, why] of [[left, `where it could not be renamed to '${newName}'`], [stays, 'where it is imported by its name alone']] as const) {
      if (names.length === 0) continue;
      const message = `'${name}' keeps its name in ${names.map(decodeURIComponent).join(', ')}, ${why}`;
      connection.sendNotification(ShowMessageNotification.type, { type: MessageType.Info, message });
    }
    return changes;
  }

  // A file that is not open, checked: on its own where that says what it
  // would in its program, as its imports write their signatures, and in its
  // program where it imports a generic type
  async function closedAnalysis(uri: string, text: string): Promise<(Pick<Analysis, 'module' | 'check' | 'recovered'> & { alone?: boolean }) | null> {
    const { module } = parse(text);
    if (!module) return null;
    const check = typecheck(module, { source: text });
    if (!check.partial) return { module: check.module, check, alone: true };
    const program = await programOf(uri, text);
    return program?.checkResult ? { module: program.module, check: program.checkResult } : null;
  }

  // The declarations of the document, for the outline, the breadcrumbs and
  // Go to Symbol. While a declaration does not parse, it is listed by its
  // name, which is read from the words it starts with.
  // The declarations of a text, with the types an analysis of it gives
  function declarationsOf(text: string, analysis: Analysis | null, positionAt: (offset: number) => Position): DocumentSymbol[] {
    // With no analysis of the text as it is, what of it parses
    const parsed = analysis ? null : parse(text);
    const recovered = parsed && !parsed.module ? recoverParse(text, parse, parsed) : null;
    const module = analysis?.module ?? parsed?.module ?? recovered?.module;
    if (!module) return [];
    const detailOf = (offset: number) => {
      if (!analysis || !answersAt(analysis, offset)) return undefined;
      const at = offsetToPosition(text, offset);
      const hint = analysis.meta.hints[`${at.line}:${at.character}`];
      // A refused value has no type to show (MetaSymbol.refused), as its
      // hover shows none
      if (hint?.symbol !== undefined && analysis.meta.symbols[hint.symbol]?.refused) return undefined;
      const type = hint && analysis.meta.types[hint.type]?.type;
      return type ? formatLine(type) : undefined;
    };
    const symbols = outline(module, text, positionAt, detailOf);
    const leftOut = leftOutSymbols(text, analysis?.recovered?.leftOut ?? recovered?.leftOut ?? [], positionAt);
    const line = (s: DocumentSymbol) => s.range.start.line;
    return [...symbols, ...leftOut].sort((a, b) => line(a) - line(b));
  }

  connection.onDocumentSymbol(whenChecked((params: DocumentSymbolParams): DocumentSymbol[] => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return [];
    const text = document.getText();
    return declarationsOf(text, analysisOf(params.textDocument.uri, text), (offset) => document.positionAt(offset));
  }));

  // Go to Symbol in Workspace: the declarations of the workspace's .ents
  // files (as the editor finds them) and of the open documents, with what
  // each is declared in. A file's are kept while its text is the same.
  const declaredIn = new Map<string, { text: string; symbols: SymbolInformation[] }>();
  // The files found last, kept for a few seconds: the editor asks again as
  // each letter of a query is written.
  let listed: { at: number; uris: string[] } | null = null;

  // `fresh`: listed now, and a listing that failed or is not all of the
  // files is thrown, with why (rename depends on what is there; a search
  // shows what it finds)
  async function workspaceFiles(fresh = false): Promise<string[]> {
    if (!options.findFiles) return [];
    const list = async (): Promise<FoundFiles> => {
      const found = await options.findFiles!(folders);
      return Array.isArray(found) ? { uris: found } : found;
    };
    if (fresh) {
      const found = await list();
      listed = { at: Date.now(), uris: found.uris };
      if (found.incomplete) throw new Error(found.incomplete);
    } else if (!listed || Date.now() - listed.at > 5000) {
      listed = { at: Date.now(), uris: (await list().catch(() => ({ uris: [] }))).uris };
    }
    return listed.uris;
  }

  async function textOf(uri: string): Promise<string | null> {
    const open = documents.get(uri);
    if (open) return open.getText();
    if (uri.startsWith('file:')) {
      const path = pathOf(uri);
      return path && options.readFile ? options.readFile(path) : null;
    }
    return options.readUri ? options.readUri(uri).catch(() => null) : null;
  }

  // The open documents, and the workspace's files that are not open
  async function sourceUris(): Promise<string[]> {
    const open = documents.all().map((d) => d.uri);
    const opened = new Set(open.map(fileOf));
    return [...open, ...(await workspaceFiles()).filter((uri) => !opened.has(fileOf(uri)))];
  }

  function symbolsOfFile(uri: string, text: string): SymbolInformation[] {
    const known = declaredIn.get(uri);
    if (known && known.text === text) return known.symbols;
    const document = TextDocument.create(uri, 'encantis', 0, text);
    const symbols: SymbolInformation[] = [];
    const flatten = (list: DocumentSymbol[], container?: string) => {
      for (const symbol of list) {
        // An import's items are the other file's declarations.
        if (symbol.kind === SymbolKind.Module) continue;
        symbols.push({ name: symbol.name, kind: symbol.kind, location: { uri, range: symbol.selectionRange }, ...(container ? { containerName: container } : {}) });
        if (symbol.children) flatten(symbol.children, symbol.name);
      }
    };
    flatten(declarationsOf(text, analysisOf(uri, text), (offset) => document.positionAt(offset)));
    declaredIn.set(uri, { text, symbols });
    return symbols;
  }

  connection.onWorkspaceSymbol(async (params: WorkspaceSymbolParams): Promise<SymbolInformation[]> => {
    // An open document is read as it is open, also where the files found
    // write its URI another way: a file is known by its real path, its
    // symbolic links resolved (an open file reached through a link to the
    // workspace's folder, or the folder through one).
    const uris = await sourceUris();
    // What the open documents answer from is checked first
    await Promise.all(uris.map((uri) => checking.get(uri)?.done));
    // The letters of the query, in order, in the name (as the editor matches)
    const query = params.query.toLowerCase();
    const matches = (name: string) => {
      let at = 0;
      for (const ch of name.toLowerCase()) if (ch === query[at]) at++;
      return at === query.length;
    };
    const results: SymbolInformation[] = [];
    for (const uri of uris) {
      const text = await textOf(uri);
      if (text === null) continue;
      for (const symbol of symbolsOfFile(uri, text)) if (matches(symbol.name)) results.push(symbol);
      if (results.length >= 1000) break;
    }
    return results;
  });

  // What the compiler inferred, in the lines asked for: the types of names
  // bound with none written, the parameters of literal arguments. Only from
  // an analysis of the text as it is now, where it answers.
  connection.languages.inlayHint.on(whenChecked((params: InlayHintParams): InlayHint[] => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return [];
    const text = document.getText();
    const analysis = analysisOf(params.textDocument.uri, text);
    if (!analysis) return [];
    const from = document.offsetAt(params.range.start);
    const to = document.offsetAt(params.range.end);
    return inlayHints(analysis, from, to, (offset) => document.positionAt(offset), (offset) => answersAt(analysis, offset));
  }));

  // The places of the symbol at a position, for the editor to highlight: where
  // it is declared and where it is assigned are writes, the other uses reads.
  // Answered as references are (see onReferences).
  connection.onDocumentHighlight(whenChecked((params: DocumentHighlightParams): DocumentHighlight[] | null => {
    // A break or continue and the do or loop it goes to, with its closing },
    // and the other branches to it: what wrapping code in a do changes shows
    const group = branchGroup(params);
    if (group) {
      const text = documents.get(params.textDocument.uri)!.getText();
      return group.places.map((p) => ({ range: rangeAt(text, p.offset, p.length), kind: DocumentHighlightKind.Text }));
    }
    const found = symbolAt(params);
    // An assignment's =, not == or a match arm's =>, and each name a set
    // assigns. Only a variable is assigned: a type's name before an = is in
    // an annotation (let p: Point = ...).
    const assigned = /^\s*(?:[-+*/%&|^]\|?|<<<?|>>>?)?=(?![=>])/;
    if (!found) {
      const member = memberAt(params);
      if (!member) return null;
      const { own, uses, length, analysis } = member;
      const { text } = analysis;
      const ranges = locationsOf(params.textDocument.uri, text, uses.map((at) => ({ at, length })));
      return uses.map((at, i) => ({ range: ranges[i].range, kind: own.includes(at) || assigned.test(text.slice(at + length, at + length + 80)) ? DocumentHighlightKind.Write : DocumentHighlightKind.Read }));
    }
    const { symbol, analysis } = found;
    if (analysis.recovered?.unseenNames.has(symbol.name)) return null;
    const variable = symbol.kind === 'local' || symbol.kind === 'param' || symbol.kind === 'global';
    const set = variable ? setTargets(analysis.module) : new Set<number>();
    const lines = analysis.text.split('\n');
    return placesOf(found).map(({ range }, i) => {
      const after = lines[range.end.line]?.slice(range.end.character) ?? '';
      const write = i === 0 || (variable && (assigned.test(after) || set.has(offsetAt(analysis.text, range.start))));
      return { range, kind: write ? DocumentHighlightKind.Write : DocumentHighlightKind.Read };
    });
  }));

  // The path of each import of another source file opens that file.
  connection.onDocumentLinks(whenChecked((params: DocumentLinkParams): DocumentLink[] => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return [];
    const text = document.getText();
    const module = analysisOf(params.textDocument.uri, text)?.module ?? parse(text).module;
    if (!module) return [];
    const links: DocumentLink[] = [];
    for (const decl of getSourceImports(module, true)) {
      const open = text.indexOf('"', decl.span.start);
      const close = open < 0 ? -1 : text.indexOf('"', open + 1);
      if (close < 0 || text.slice(open + 1, close) !== decl.module) continue;
      let target: string;
      try {
        target = new URL(decl.module.endsWith('.ents') ? decl.module : `${decl.module}.ents`, params.textDocument.uri).href;
      } catch {
        continue;
      }
      links.push({ range: { start: document.positionAt(open + 1), end: document.positionAt(close) }, target });
    }
    return links;
  }));

  // The uses of a name are those of its file, and for one that files share
  // (an export, an import of it) those of every file that has it.
  connection.onReferences(whenChecked((params: ReferenceParams): Location[] | null | Promise<Location[]> => {
    // A label: where its do or loop names it, and the branches that name it
    const branches = branchesAt(params);
    const label = branches && labelAt(branches.module, branches.offset);
    if (label) {
      const keys = params.context?.includeDeclaration ? label.places : label.places.filter((at) => at !== label.declared);
      return keys.map((at) => ({ uri: params.textDocument.uri, range: rangeAt(branches.text, at, label.name.length) }));
    }
    const shared = sharedAt(params);
    if (shared) {
      return referencesTo(filesBy(reader()), shared, params.context?.includeDeclaration === true).then((found) =>
        found.flatMap(({ uri, text, places }) => locationsOf(uri, text, places)),
      );
    }
    // A field, in every file that names it
    const field = fieldHere(params);
    if (field) {
      const all = params.context?.includeDeclaration === true;
      return field.then((found) => found.flatMap(({ uri, text, places, declared }) => locationsOf(uri, text, places.filter((l) => all || !declared.includes(l.offset)).map((l) => ({ at: l.offset, length: l.length })))));
    }
    const found = symbolAt(params);
    if (!found) {
      const member = memberAt(params);
      if (!member) return null;
      const { own, elsewhere, uses, length, analysis } = member;
      const { uri } = params.textDocument;
      const all = params.context?.includeDeclaration === true;
      return [...(all ? elsewhere : []), ...locationsOf(uri, analysis.text, uses.filter((at) => all || !own.includes(at)).map((at) => ({ at, length })))];
    }
    const { symbol, analysis } = found;
    // A use in what was left out, or in a declaration that can differ once
    // that is written again, may not be listed.
    if (analysis.recovered?.unseenNames.has(symbol.name)) return null;
    return placesOf(found).slice(params.context?.includeDeclaration ? 0 : 1);
  }));

  // The places of the field a position of an open document names, in every
  // file that names it (fieldsTo), and in the document where its program does
  // not load
  function fieldHere(params: TextDocumentPositionParams): Promise<FieldFound[]> | null {
    const { uri } = params.textDocument;
    const document = documents.get(uri);
    const analysis = document && analysisOf(uri, document.getText());
    const word = analysis && wordAt(params.textDocument.uri, analysis.text, document.offsetAt(params.position));
    if (!word || !answersAt(analysis, word.start) || analysis.recovered?.unseenNames.has(word.word)) return null;
    const field = fieldAt(analysis.text, analysis.module, analysis.check, word.start);
    if (!field) return null;
    const declared = field.declared.map((d) => ({ uri: d.file === null ? uri : documentAt(d.file, uri)?.uri ?? uriFor(d.file, uri), offset: d.offset }));
    return fieldsTo(filesBy(reader()), declared, field.name).then(({ found }) => {
      if (found.some((f) => fileOf(f.uri) === fileOf(uri))) return found;
      const places = fieldLocations(analysis.check, field.declared, field.name.length).filter((l) => answersAt(analysis, l.offset));
      return [{ uri, text: analysis.text, places, declared: field.declared.flatMap((d) => (d.file === null ? [d.offset] : [])) }, ...found];
    });
  }

  // The name files share that is written at a position of an open document
  function sharedAt(params: TextDocumentPositionParams): SharedName | null {
    const document = documents.get(params.textDocument.uri);
    const analysis = document && analysisOf(document.uri, document.getText());
    const word = analysis && wordAt(params.textDocument.uri, analysis.text, document.offsetAt(params.position));
    if (!word || !answersAt(analysis, word.start) || analysis.recovered?.unseenNames.has(word.word)) return null;
    return sharedNamed(sharedOfAnalysis(document.uri, analysis), word.start);
  }

  // -----------------------------------------------------------------------------
  // Call hierarchy
  // -----------------------------------------------------------------------------

  // The calls of a file, and what can call or be called in it
  interface FileCalls {
    document: TextDocument;
    holders: Holder[];
    calls: Call[];
    shared: SharedName[];
    // The texts of the files of its program, by their paths, where it was
    // checked in it
    sources?: ReadonlyMap<string, string>;
  }
  // Those of an open document are kept with its analysis. Those of another
  // file are kept while its text is the same (and that of each file of its
  // program, where it took that to check it), and its check is not.
  // `declared` has the holders of each file, for one that is only called.
  const callsOfAnalysis = new WeakMap<Analysis, FileCalls>();
  const callsOfFile = new Map<string, FileCalls>();
  const declared = new Map<string, Pick<FileCalls, 'document' | 'holders'>>();
  const sharedByAnalysis = new WeakMap<Analysis, SharedName[]>();

  // Each file's text as it is now, read once for a request
  type Read = (uri: string) => Promise<string | null>;
  function reader(): Read {
    const texts = new Map<string, Promise<string | null>>();
    return (uri) => {
      let text = texts.get(uri);
      if (!text) {
        const path = pathFor(uri);
        const open = path === null ? undefined : documentAt(path, uri);
        text = open ? Promise.resolve(open.getText()) : textOf(uri);
        texts.set(uri, text);
      }
      return text;
    };
  }

  async function declaredBy(uri: string, read: Read): Promise<Pick<FileCalls, 'document' | 'holders'> | null> {
    const text = await read(uri);
    const known = declared.get(uri);
    if (text === null || known?.document.getText() === text) return known ?? null;
    const parsed = parse(text);
    const module = parsed.module ?? recoverParse(text, parse, parsed)?.module;
    if (!module) return null;
    const found = { document: TextDocument.create(uri, 'encantis', 0, text), holders: holdersOf(module, text) };
    declared.set(uri, found);
    return found;
  }

  // The URI of the file a path names in an import of a file
  const importedBy = (uri: string) => (spec: string): string | null => {
    const path = pathFor(uri);
    const target = path === null ? null : resolveModulePath(spec, path);
    return target && (documentAt(target, uri)?.uri ?? uriFor(target, uri));
  };

  function callsIn(document: TextDocument, module: Module, check: TypeCheckResult): Omit<FileCalls, 'shared'> {
    const holders = holdersOf(module, document.getText());
    return { document, holders, calls: callsOf(module, check, document.getText(), holders, importedBy(document.uri)) };
  }

  function sharedOfAnalysis(uri: string, analysis: Analysis): SharedName[] {
    let shared = sharedByAnalysis.get(analysis);
    if (!shared) {
      shared = sharedNames(analysis.module, analysis.check, analysis.text, uri, importedBy(uri)).filter((s) => answersAt(analysis, s.at));
      for (const s of shared) s.uses = s.uses.filter((at) => answersAt(analysis, at));
      sharedByAnalysis.set(analysis, shared);
    }
    return shared;
  }

  // The names a file shares with others
  async function sharedIn(uri: string, read: Read): Promise<SharedName[]> {
    const open = documents.get(uri);
    if (!open) return (await fileCalls(uri, read))?.shared ?? [];
    await checking.get(uri)?.done;
    const analysis = analysisOf(uri, open.getText());
    return analysis ? sharedOfAnalysis(uri, analysis) : [];
  }

  const filesBy = (read: Read): Files => ({ list: sourceUris, read, shared: (uri) => sharedIn(uri, read), fields: (uri) => fieldsIn(uri, read) });

  // What a file's program says of the fields its files name, kept by the URI of
  // the file while the text of each file of the program is the same. With
  // `instead` (see programOf), checked again and not kept.
  const programFields = new Map<string, FileFields[]>();
  async function fieldsIn(uri: string, read: Read, instead?: ReadonlyMap<string, string>): Promise<FileFields[] | null> {
    const kept = instead ? undefined : programFields.get(uri);
    if (kept) {
      let same = true;
      for (const t of kept) if ((await read(uriFor(t.path, uri))) !== t.text) same = false;
      if (same) return kept;
    }
    const text = await read(uri);
    const program = text === null ? null : await programOf(uri, text, instead);
    if (!program?.sources) return null;
    const tables = fieldsOf(program.program, program.sources);
    if (!instead) programFields.set(uri, tables);
    return tables;
  }

  async function fileCalls(uri: string, read: Read): Promise<FileCalls | null> {
    const open = documents.get(uri);
    if (open) {
      await checking.get(uri)?.done;
      const analysis = analysisOf(uri, open.getText());
      if (!analysis) return null;
      let found = callsOfAnalysis.get(analysis);
      if (!found) {
        // (a copy: an open document's text changes in place)
        found = { ...callsIn(TextDocument.create(uri, 'encantis', open.version, analysis.text), analysis.module, analysis.check), shared: sharedOfAnalysis(uri, analysis) };
        found.calls = found.calls.filter((call) => answersAt(analysis, call.at));
        callsOfAnalysis.set(analysis, found);
      }
      return found;
    }
    const text = await read(uri);
    if (text === null) return null;
    const known = callsOfFile.get(uri);
    if (known?.document.getText() === text) {
      let same = true;
      for (const [path, source] of known.sources ?? []) if ((await read(uriFor(path, uri))) !== source) same = false;
      if (same) return known;
    }
    const alone = checkedAlone(text);
    if (!alone) return null;
    const program = importsAlone(alone.module) ? await programOf(uri, text) : null;
    const { module, check } = program?.checkResult ? { module: program.module, check: program.checkResult } : alone;
    const found: FileCalls = { ...(program?.sources ? { sources: program.sources } : {}), ...callsIn(TextDocument.create(uri, 'encantis', 0, text), module, check), shared: sharedNames(module, check, text, uri, importedBy(uri)) };
    // (one whose program does not load may load the next time)
    if (program || !importsAlone(module)) callsOfFile.set(uri, found);
    return found;
  }

  function callItem(document: TextDocument, holder: Holder): CallHierarchyItem {
    const range = (start: number, end: number): Range => ({ start: document.positionAt(start), end: document.positionAt(end) });
    const { name, kind, detail } = holder;
    return { name, kind, ...(detail ? { detail } : {}), uri: document.uri, range: range(holder.start, holder.end), selectionRange: range(holder.nameAt, holder.nameEnd) };
  }

  // The function a call in a file calls, as an item where it is declared
  async function targetItem({ document, holders }: FileCalls, to: Target, read: Read): Promise<CallHierarchyItem | null> {
    if ('at' in to) {
      const holder = holderNamedAt(holders, to.at);
      return holder ? callItem(document, holder) : null;
    }
    const there = await declaredBy(to.uri, read);
    const holder = there?.holders.find((h) => h.exported === to.name);
    return there && holder ? callItem(there.document, holder) : null;
  }

  // At a function's name, where it is declared, imported, called or given,
  // the function: the one another source file exports, for an import of it.
  // (A test calls functions, and is called by none.)
  const CALLABLE: ReadonlySet<SymbolKind> = new Set([SymbolKind.Function, SymbolKind.Namespace]);
  connection.languages.callHierarchy.onPrepare(whenChecked(async (params: TextDocumentPositionParams): Promise<CallHierarchyItem[] | null> => {
    const document = documents.get(params.textDocument.uri);
    const word = document && wordAt(params.textDocument.uri, document.getText(), document.offsetAt(params.position));
    const read = reader();
    const file = document && (await fileCalls(document.uri, read));
    if (!word || !file) return null;
    const call = file.calls.find((c) => c.at === word.start);
    const called = call && (await targetItem(file, call.to, read));
    if (called) return [called];
    // (the item of a function imported again is at the first import)
    const exported = exportAt(params);
    const there = exported ? await declaredBy(exported.uri, read) : file;
    const at = exported && there ? there.document.offsetAt(exported.range.start) : word.start;
    const holder = there && holderNamedAt(there.holders, at);
    return holder && CALLABLE.has(holder.kind) ? [callItem(there.document, holder)] : null;
  }));

  // The calls of a function, by what holds them: in its own file, and in the
  // files of the workspace that import it by the name it is exported by
  connection.languages.callHierarchy.onIncomingCalls(async ({ item }): Promise<CallHierarchyIncomingCall[] | null> => {
    const read = reader();
    const there = await declaredBy(item.uri, read);
    const holder = there && holderNamedAt(there.holders, there.document.offsetAt(item.selectionRange.start));
    if (!holder) return null;
    const own = fileOf(item.uri);
    const found: CallHierarchyIncomingCall[] = [];
    const add = async (uri: string, calls: (to: Target) => boolean) => {
      const file = await fileCalls(uri, read);
      const by = new Map<Holder, Range[]>();
      for (const { to, from, at, length } of file?.calls ?? []) {
        if (file && calls(to)) by.set(from, [...(by.get(from) ?? []), { start: file.document.positionAt(at), end: file.document.positionAt(at + length) }]);
      }
      for (const [from, fromRanges] of by) if (file) found.push({ from: callItem(file.document, from), fromRanges });
    };
    await add(item.uri, (to) => 'at' in to && to.at === holder.nameAt);
    if (holder.exported === undefined) return found;
    for (const uri of await importersOf(filesBy(read), item.uri, { exported: holder.exported })) {
      await add(uri, (to) => 'uri' in to && to.name === holder.exported && fileOf(to.uri) === own);
    }
    return found;
  });

  // The functions a function calls, each with where it calls them. A nested
  // function's calls are its own.
  connection.languages.callHierarchy.onOutgoingCalls(async ({ item }): Promise<CallHierarchyOutgoingCall[] | null> => {
    const read = reader();
    const file = await fileCalls(item.uri, read);
    if (!file) return null;
    const caller = file.document.offsetAt(item.selectionRange.start);
    const by = new Map<string, { to: Target; fromRanges: Range[] }>();
    for (const { from, to, at, length } of file.calls) {
      if (from.nameAt !== caller) continue;
      const key = JSON.stringify(to);
      const group = by.get(key) ?? { to, fromRanges: [] };
      group.fromRanges.push({ start: file.document.positionAt(at), end: file.document.positionAt(at + length) });
      by.set(key, group);
    }
    const found: CallHierarchyOutgoingCall[] = [];
    for (const { to, fromRanges } of by.values()) {
      const called = await targetItem(file, to, read);
      if (called) found.push({ to: called, fromRanges });
    }
    return found;
  });

  // -----------------------------------------------------------------------------
  // Semantic Tokens Handler
  // -----------------------------------------------------------------------------

  connection.languages.semanticTokens.on(whenChecked((params) => {
    const document = documents.get(params.textDocument.uri);
    if (!document) return { data: [] };

    const cached = analysisCache.get(params.textDocument.uri);
    if (!cached) return { data: [] };

    const { meta } = cached;
    const builder = new SemanticTokensBuilder();

    // Collect all tokens first, then sort by position (required by SemanticTokensBuilder)
    const tokens: { line: number; col: number; len: number; type: number; modifiers: number }[] = [];

    // Process all hints from meta - these give us positions and types
    for (const [key, hint] of Object.entries(meta.hints)) {
      const [lineStr, colStr] = key.split(':');
      const line = parseInt(lineStr, 10);
      const col = parseInt(colStr, 10);

      // Determine token type and modifiers
      let tokenType: number;
      let modifiers = 0;

      if (hint.symbol !== undefined) {
        const symbol = meta.symbols[hint.symbol];
        if (symbol) {
          const isDef = symbol.def === key;
          if (symbol.kind === 'comptime' && !meta.types[symbol.type]?.type.includes('->')) {
            // A comptime value parameter (comptime n: u32) is a parameter; a
            // comptime function parameter stands for a function
            tokenType = 2;
            modifiers = symbolKindToModifiers('param', isDef);
          } else {
            tokenType = symbolKindToTokenType(symbol.kind);
            modifiers = symbolKindToModifiers(symbol.kind, isDef);
          }
        } else {
          continue;
        }
      } else if (hint.parentKind === 'variant') {
        // A variant of an enum the module does not declare, which has no
        // symbol here, is a variant all the same
        tokenType = symbolKindToTokenType('variant');
        modifiers = symbolKindToModifiers('variant', hint.declares === true);
      } else {
        // No symbol - check the type to determine token type
        const typeStr = meta.types[hint.type]?.type ?? '';
        if (typeStr.startsWith('(') && typeStr.includes('->')) {
          tokenType = 1; // function
        } else {
          // Skip hints without symbols that don't map to a semantic token
          continue;
        }
      }

      tokens.push({ line, col, len: hint.len, type: tokenType, modifiers });
    }

    // Sort by line, then by column
    tokens.sort((a, b) => a.line - b.line || a.col - b.col);

    // Push sorted tokens to builder
    for (const token of tokens) {
      builder.push(token.line, token.col, token.len, token.type, token.modifiers);
    }

    return builder.build();
  }));

  // The word at an offset of a document. A name an import gives alone is one,
  // in its quotes: any other string is a word with its quotes.
  function wordAt(uri: string, text: string, offset: number): ReturnType<typeof getWordAtOffset> {
    const word = getWordAtOffset(text, offset);
    const module = word?.word.startsWith('"') ? analysisOf(uri, text)?.module : undefined;
    const found = word && module && importItemAt(module, word.start);
    return found && importedAlone(found.item) ? { word: found.item.name, start: word.start + 1, end: word.end - 1 } : word;
  }

  function getWordAtOffset(text: string, offset: number): { word: string; start: number; end: number } | null {
    // A literal (a string, one in single quotes) is one word, on as many lines as it goes on for.
    const literal = literalAt(text, offset);
    if (literal) return literal;

    // Handle brackets as single-character "words" for hover hints
    const ch = text[offset];
    if (ch === '[' || ch === ']') {
      return { word: ch, start: offset, end: offset + 1 };
    }
    // Handle .* dereference - treat * as hoverable when preceded by dot
    if (ch === '*' && offset > 0 && text[offset - 1] === '.') {
      return { word: '*', start: offset, end: offset + 1 };
    }

    let start = offset;
    let end = offset;
    while (start > 0 && isWordChar(text[start - 1])) start--;
    while (end < text.length && isWordChar(text[end])) end++;
    // A name starts with a letter: a minus before it negates it (-k).
    while (text[start] === '-' && /[A-Za-z_]/.test(text[start + 1] ?? '')) start++;
    if (start === end) return null;
    return { word: text.slice(start, end), start, end };
  }

  function isWordChar(ch: string): boolean {
    return /[a-zA-Z0-9_]/.test(ch);
  }

  // -----------------------------------------------------------------------------
  // Formatting
  // -----------------------------------------------------------------------------

  connection.onDocumentFormatting((params) => {
    const doc = documents.get(params.textDocument.uri);
    if (!doc) return [];
    const text = doc.getText();
    const formatted = formatEncantis(text);
    if (formatted === text) return [];
    return [{
      range: {
        start: { line: 0, character: 0 },
        end: doc.positionAt(text.length),
      },
      newText: formatted,
    }];
  });

  // -----------------------------------------------------------------------------
  // Document Events
  // -----------------------------------------------------------------------------

  // A file changed outside the client (another tool, git): where it is not
  // open, the server reads it from where it is saved, so the open documents
  // whose programs have it are checked again, and what was listed of it is
  // dropped. An open document is the client's, as it has it.
  connection.onInitialized(() => {
    if (watchesFiles) void connection.client.register(DidChangeWatchedFilesNotification.type, { watchers: [{ globPattern: '**/*.ents' }] });
  });
  // A file made or removed can be one a program could not find: each open
  // document is checked again then.
  connection.onDidChangeWatchedFiles((params: DidChangeWatchedFilesParams) => {
    const again = new Set<TextDocument>();
    for (const change of params.changes) {
      if (documents.get(change.uri)) continue;
      declaredIn.delete(change.uri);
      declared.delete(change.uri);
      callsOfFile.delete(change.uri);
      for (const document of documents.all()) {
        const reads = change.type !== FileChangeType.Changed ? sameFileSystem(document.uri, change.uri) : readsFile(document.uri, change.uri);
        if (reads) again.add(document);
      }
    }
    for (const document of again) validateTextDocument(document);
  });

  documents.onDidClose(e => {
    analysisCache.delete(e.document.uri);
    lastParsed.delete(e.document.uri);
    connection.sendDiagnostics({ uri: e.document.uri, diagnostics: [] });
    // Closed, the file is read where it is saved, which can differ.
    programFiles.delete(e.document.uri);
    revalidateImporters(e.document.uri);
  });

  // -----------------------------------------------------------------------------
  // Start Server
  // -----------------------------------------------------------------------------

  documents.listen(connection);
  connection.listen();
}

