// =============================================================================
// WAT Preview
// A read-only document beside an Encantis file with the WAT it compiles to.
// Shared by the desktop and web extensions.
// =============================================================================

import * as vscode from 'vscode';
import { compileToWat, type OptLevel, type Optimizer, type RenderedWat, renderWat, type WatDisplayMode } from './wat';
import { linesOf, linksOf, sourceOf, type WatLinks } from './watLinks';

export const WAT_SCHEME = 'encantis-wat';

const OPT_LEVELS: OptLevel[] = ['none', 'optimize', 'release'];

// How long a preview waits after an edit before it compiles again. Compiling
// (and optimizing) runs in the extension host: on each keystroke, a large
// program (examples/browser/lantern.ents) would hold it up to a second.
const REFRESH_DELAY_MS = 300;

// The path the loader names a source file by. A program on disk is loaded
// from file paths; one elsewhere (a web editor's virtual file system) from
// the paths of its URIs, and its files are found again beside it.
function pathOf(uri: vscode.Uri): string {
  return uri.scheme === 'file' ? uri.fsPath : uri.path;
}

function uriOf(path: string, entry: vscode.Uri): vscode.Uri {
  return entry.scheme === 'file' ? vscode.Uri.file(path) : entry.with({ path });
}

export class WatPreviewProvider implements vscode.TextDocumentContentProvider, vscode.DefinitionProvider {
  private _onDidChange = new vscode.EventEmitter<vscode.Uri>();
  readonly onDidChange = this._onDidChange.event;

  private _cache = new Map<string, string>();
  // The links of each preview's text to its sources, found when first asked
  // for, as they take codegen a second run
  private _links = new Map<string, { text: string; find: () => Promise<WatLinks> }>();
  // The files each preview's program was read from, by the preview's URI:
  // a change to any of them changes the preview.
  private _programFiles = new Map<string, Set<string>>();
  // The size of each preview's module, and the previews waiting to refresh
  private _sizes = new Map<string, number | null>();
  private _pending = new Map<string, ReturnType<typeof setTimeout>>();
  private _mode: WatDisplayMode = 'folded';
  private _optLevel: OptLevel = 'none';
  private _withTests = false;
  private _modeBar: vscode.StatusBarItem;
  private _optBar: vscode.StatusBarItem;
  private _testsBar: vscode.StatusBarItem;
  private _sizeBar: vscode.StatusBarItem;

  // The optimizer is loaded the first time it is used. Until then, and where
  // it could not be, the preview is shown not optimized, and says why.
  private _optimizerIs: 'unloaded' | 'loading' | 'loaded' | { failed: string } = 'unloaded';

  constructor(private readonly _optimizer: Optimizer) {
    this._modeBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 103);
    this._modeBar.command = 'encantis.cycleWatMode';
    this._optBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 102);
    this._optBar.command = 'encantis.cycleWatOpt';
    this._testsBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 101);
    this._testsBar.command = 'encantis.toggleWatTests';
    this._sizeBar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
    this._updateStatusBar();
    this.syncStatusBar();
  }

  cycleMode(): void {
    const modes: WatDisplayMode[] = this._optLevel === 'none' ? ['raw', 'flat', 'folded'] : ['flat', 'folded'];
    this._mode = modes[(modes.indexOf(this._mode) + 1) % modes.length];
    this._updateStatusBar();
    this._refreshAll();
  }

  cycleOpt(): void {
    this._optLevel = OPT_LEVELS[(OPT_LEVELS.indexOf(this._optLevel) + 1) % OPT_LEVELS.length];
    if (this._optLevel !== 'none' && this._mode === 'raw') this._mode = 'folded';
    if (this._optLevel !== 'none') this._loadOptimizer();
    this._updateStatusBar();
    this._refreshAll();
  }

  private _loadOptimizer(): void {
    if (this._optimizerIs === 'loading' || this._optimizerIs === 'loaded') return;
    this._optimizerIs = 'loading';
    const done = (is: 'loaded' | { failed: string }) => {
      this._optimizerIs = is;
      this._updateStatusBar();
      if (this._optLevel !== 'none') this._refreshAll();
    };
    this._optimizer.load().then(
      () => done('loaded'),
      (e) => done({ failed: e instanceof Error ? e.message : String(e) }),
    );
  }

  // What a preview that should be optimized and is not yet says first
  private _notOptimized(): string | null {
    const is = this._optimizerIs;
    if (is === 'loaded') return null;
    return typeof is === 'object' ? `;; Not optimized: binaryen could not be loaded: ${is.failed.split('\n')[0]}` : ';; Not optimized yet: loading binaryen';
  }

  toggleTests(): void {
    this._withTests = !this._withTests;
    this._updateStatusBar();
    this._refreshAll();
  }

  private _refreshAll(): void {
    this._cache.clear();
    for (const timer of this._pending.values()) clearTimeout(timer);
    this._pending.clear();
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.uri.scheme === WAT_SCHEME) {
        this._onDidChange.fire(doc.uri);
      }
    }
  }

  private _updateStatusBar(): void {
    this._modeBar.text = `WAT: ${this._mode}`;
    this._modeBar.tooltip = 'Click to cycle display mode (raw / flat / folded)';
    const optLabels: Record<OptLevel, string> = { none: 'opt: off', optimize: 'opt: -O', release: 'opt: release' };
    const loading = this._optimizerIs === 'loading' && this._optLevel !== 'none';
    this._optBar.text = `${loading ? '$(loading~spin) ' : ''}${optLabels[this._optLevel]}`;
    this._optBar.tooltip = 'Click to cycle optimization (off / -O as `encantis wasm -O` / release as `encantis wasm --release`)';
    this._testsBar.text = this._withTests ? '$(beaker) tests' : '$(beaker)';
    this._testsBar.tooltip = this._withTests ? 'Tests included — click to hide' : 'Tests hidden — click to show';
  }

  // The preview in front: the active editor, the preview of the active
  // editor's file where it is visible, or else a visible one
  private _shownPreview(): vscode.Uri | undefined {
    const active = vscode.window.activeTextEditor?.document.uri;
    if (active?.scheme === WAT_SCHEME) return active;
    const visible = vscode.window.visibleTextEditors.map(e => e.document.uri).filter(uri => uri.scheme === WAT_SCHEME);
    const own = active && WatPreviewProvider.encodeUri(active).toString();
    return visible.find(uri => uri.toString() === own) ?? visible[0];
  }

  // The status bar is shown while a preview is visible, with the size of the
  // module of the preview in front. (VS Code tells of a closed preview only
  // when it lets go of the document, minutes later.)
  syncStatusBar(): void {
    const shown = this._shownPreview();
    const items = [this._modeBar, this._optBar, this._testsBar, this._sizeBar];
    if (!shown) {
      for (const item of items) item.hide();
      return;
    }
    const size = this._sizes.get(shown.toString());
    if (size === undefined || size === null) {
      this._sizeBar.text = '';
      this._sizeBar.tooltip = undefined;
    } else {
      this._sizeBar.text = size < 1024 ? `${size} B` : `${(size / 1024).toFixed(1)} KB`;
      this._sizeBar.tooltip = `WASM binary size: ${size.toLocaleString()} bytes`;
    }
    for (const item of items) item.show();
  }

  // The source's path and URI are kept as they are: a # or a ? in a file's
  // name is part of the name.
  static encodeUri(sourceUri: vscode.Uri): vscode.Uri {
    return vscode.Uri.from({ scheme: WAT_SCHEME, path: `${sourceUri.path}.wat`, query: sourceUri.toString() });
  }

  static decodeUri(watUri: vscode.Uri): vscode.Uri {
    return vscode.Uri.parse(watUri.query);
  }

  // A source file changed: the previews whose programs have it change, once
  // the edits stop for a moment.
  refresh(sourceUri: vscode.Uri): void {
    const changed = sourceUri.toString();
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.uri.scheme !== WAT_SCHEME) continue;
      const key = doc.uri.toString();
      const files = this._programFiles.get(key);
      if (WatPreviewProvider.decodeUri(doc.uri).toString() !== changed && !files?.has(changed)) continue;
      clearTimeout(this._pending.get(key));
      const uri = doc.uri;
      this._pending.set(
        key,
        setTimeout(() => {
          this._pending.delete(key);
          this._cache.delete(key);
          this._onDidChange.fire(uri);
        }, REFRESH_DELAY_MS),
      );
    }
  }

  provideTextDocumentContent(uri: vscode.Uri): string | Thenable<string> {
    const cacheKey = uri.toString();
    const cached = this._cache.get(cacheKey);
    if (cached !== undefined) return cached;

    const sourceUri = WatPreviewProvider.decodeUri(uri);
    return this._render(sourceUri, cacheKey);
  }

  private async _render(sourceUri: vscode.Uri, cacheKey: string): Promise<string> {
    const files = new Set<string>();
    // A file is read from its open document where it has one, so that the
    // preview is of the text being edited, and else from where it is saved.
    const readFile = async (path: string): Promise<string | null> => {
      const uri = uriOf(path, sourceUri);
      files.add(uri.toString());
      const open = vscode.workspace.textDocuments.find(d => d.uri.toString() === uri.toString());
      if (open) return open.getText();
      try {
        return new TextDecoder().decode(await vscode.workspace.fs.readFile(uri));
      } catch {
        return null;
      }
    };
    const entry = await vscode.workspace.openTextDocument(sourceUri);
    const entryPath = pathOf(entry.uri);
    let text: string;
    let wasmSize: number | null = null;
    const mode = this._mode;
    const unoptimized = this._optLevel === 'none' ? null : this._notOptimized();
    const optLevel = unoptimized === null ? this._optLevel : 'none';
    this._links.delete(cacheKey);
    try {
      const compiled = await compileToWat(entryPath, path => (path === entryPath ? Promise.resolve(entry.getText()) : readFile(path)), this._withTests);
      if ('error' in compiled) {
        text = compiled.error;
      } else {
        const rendered: RenderedWat = await renderWat(compiled.wat, mode, optLevel, this._optimizer);
        if (unoptimized !== null) rendered.text = `${unoptimized}\n${rendered.text}`;
        ({ text, wasmSize } = rendered);
        let links: Promise<WatLinks> | undefined;
        const find = () => {
          links ??= linksOf(compiled, rendered, mode, this._optimizer);
          return links;
        };
        this._links.set(cacheKey, { text, find });
      }
    } catch (e) {
      text = `;; Internal compiler error: ${e instanceof Error ? e.message : String(e)}`;
    }
    files.add(entry.uri.toString());
    this._programFiles.set(cacheKey, files);
    this._cache.set(cacheKey, text);
    this._sizes.set(cacheKey, wasmSize);
    this.syncStatusBar();
    return text;
  }

  // The links of a preview's text, or null for a text that has none
  private async _linksOf(doc: vscode.TextDocument): Promise<WatLinks | null> {
    const found = this._links.get(doc.uri.toString());
    return found && found.text === doc.getText() ? found.find() : null;
  }

  // Go to Definition in a preview: the source of the code at a position
  async provideDefinition(doc: vscode.TextDocument, position: vscode.Position): Promise<vscode.Location | null> {
    const links = await this._linksOf(doc);
    const place = links && sourceOf(links, doc.getText(), doc.offsetAt(position));
    if (!place) return null;
    return new vscode.Location(uriOf(place.path, WatPreviewProvider.decodeUri(doc.uri)), new vscode.Position(place.line, place.column));
  }

  // The preview in which the code of a source is to be shown: the one in
  // front, where the source is of its program, or else the source's own
  previewFor(source: vscode.Uri): vscode.Uri {
    const shown = this._shownPreview();
    return shown && this._programFiles.get(shown.toString())?.has(source.toString()) ? shown : WatPreviewProvider.encodeUri(source);
  }

  // The lines of a preview whose code comes from lines of a source
  async linesOf(doc: vscode.TextDocument, source: vscode.Uri, first: number, last: number): Promise<[number, number][]> {
    const links = await this._linksOf(doc);
    const entry = WatPreviewProvider.decodeUri(doc.uri);
    return links ? linesOf(links, doc.getText(), (path) => uriOf(path, entry).toString() === source.toString(), first, last) : [];
  }

  // A preview was closed: what it was of is forgotten.
  forget(watUri: vscode.Uri): void {
    const key = watUri.toString();
    clearTimeout(this._pending.get(key));
    this._pending.delete(key);
    this._cache.delete(key);
    this._links.delete(key);
    this._programFiles.delete(key);
    this._sizes.delete(key);
  }

  dispose(): void {
    this._onDidChange.dispose();
    this._modeBar.dispose();
    this._optBar.dispose();
    this._testsBar.dispose();
    this._sizeBar.dispose();
    for (const timer of this._pending.values()) clearTimeout(timer);
    this._pending.clear();
    this._cache.clear();
    this._links.clear();
    this._programFiles.clear();
    this._sizes.clear();
  }
}

// The preview's commands and events, as both extensions register them
export function registerWatPreview(context: vscode.ExtensionContext, optimizer: Optimizer): void {
  const watProvider = new WatPreviewProvider(optimizer);

  const open = (beside: boolean) => {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== 'encantis') {
      vscode.window.showErrorMessage('Open an Encantis (.ents) file first');
      return;
    }
    const watUri = WatPreviewProvider.encodeUri(editor.document.uri);
    vscode.workspace.openTextDocument(watUri).then(doc => {
      vscode.window.showTextDocument(
        doc,
        beside ? { viewColumn: vscode.ViewColumn.Beside, preview: false, preserveFocus: true } : { preview: false },
      );
    });
  };

  // Selects the code of the selected lines in the preview, which is opened
  // where there is none
  const reveal = async () => {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== 'encantis') {
      vscode.window.showErrorMessage('Open an Encantis (.ents) file first');
      return;
    }
    const { document, selection } = editor;
    const doc = await vscode.workspace.openTextDocument(watProvider.previewFor(document.uri));
    const open = vscode.window.visibleTextEditors.find(e => e.document.uri.toString() === doc.uri.toString());
    const shown = await vscode.window.showTextDocument(doc, { viewColumn: open?.viewColumn ?? vscode.ViewColumn.Beside, preview: false, preserveFocus: true });
    const lines = await watProvider.linesOf(doc, document.uri, selection.start.line, selection.end.line);
    if (lines.length === 0) {
      vscode.window.showInformationMessage('No code in the WAT preview comes from here.');
      return;
    }
    shown.selections = lines.map(([first, last]) => new vscode.Selection(first, 0, last, doc.lineAt(last).text.length));
    shown.revealRange(shown.selections[0], vscode.TextEditorRevealType.InCenterIfOutsideViewport);
  };

  context.subscriptions.push(
    watProvider,
    vscode.workspace.registerTextDocumentContentProvider(WAT_SCHEME, watProvider),
    vscode.languages.registerDefinitionProvider({ scheme: WAT_SCHEME }, watProvider),
    vscode.commands.registerCommand('encantis.revealInWat', reveal),
    vscode.commands.registerCommand('encantis.openWatPreview', () => open(false)),
    vscode.commands.registerCommand('encantis.openWatPreviewSide', () => open(true)),
    vscode.commands.registerCommand('encantis.cycleWatMode', () => watProvider.cycleMode()),
    vscode.commands.registerCommand('encantis.cycleWatOpt', () => watProvider.cycleOpt()),
    vscode.commands.registerCommand('encantis.toggleWatTests', () => watProvider.toggleTests()),
    vscode.workspace.onDidChangeTextDocument(e => {
      if (e.document.languageId === 'encantis') watProvider.refresh(e.document.uri);
    }),
    vscode.workspace.onDidCloseTextDocument(doc => {
      if (doc.uri.scheme === WAT_SCHEME) watProvider.forget(doc.uri);
    }),
    vscode.window.onDidChangeVisibleTextEditors(() => watProvider.syncStatusBar()),
    vscode.window.onDidChangeActiveTextEditor(() => watProvider.syncStatusBar()),
  );
}
