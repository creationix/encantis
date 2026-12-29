// The source files on disk: what `encantis lsp` reads of a workspace, and
// what `encantis references` and `rename` look in, the folder of a file.

import { execFile } from 'node:child_process';
import { type Dirent, existsSync, lstatSync, statSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { typecheckProgram } from '@encantis/compiler/checker';
import { loadModule, resolveModulePath } from '@encantis/compiler/loader';
import { pathFor, uriOf } from './paths';
import type { FoundFiles } from './serve';
import { checkedAlone, type Files, fieldsOf, importsAlone, type SharedName, sharedNames } from './shared';

// More files than a workspace of source has: past this many, the rest are
// not looked for.
const MOST_FILES = 10000;

export const readSource = (path: string): Promise<string | null> => readFile(path, 'utf8').catch(() => null);

// The URIs of the .ents files in the folders (file: URIs) and the folders in
// them, except hidden folders (.git) and node_modules. In a git repository
// they are those git lists, which leaves out what it ignores; elsewhere, and
// where git gives no list, those a walk of the folders finds, which asks git
// in each repository it comes to. Links are not followed, so a link to a
// folder that holds it ends no walk. Where the listing is not all of them, it
// says why: a folder it could not read, or more files than `most`, after
// which it stops.
export async function sourceFiles(folders: string[], most = MOST_FILES): Promise<FoundFiles> {
  const found = new Set<string>();
  let incomplete: string | undefined;
  let stopped = false;
  const add = (path: string) => {
    const uri = uriOf(path);
    if (stopped || found.has(uri)) return;
    if (found.size < most) {
      found.add(uri);
      return;
    }
    incomplete ??= `there are more than ${most} .ents files, and the rest were not looked for`;
    stopped = true;
  };
  const list = async (dir: string): Promise<void> => {
    const listed = await listedByGit(dir);
    if (!listed) return walk(dir);
    incomplete ??= listed.incomplete;
    for (const path of listed.files) add(path);
    for (const inner of listed.repositories) if (!stopped) await list(inner);
  };
  const walk = async (dir: string): Promise<void> => {
    let entries: Dirent[];
    try {
      entries = await readdir(dir, { withFileTypes: true });
    } catch (e) {
      incomplete ??= `${dir} could not be read (${(e as NodeJS.ErrnoException).code ?? (e as Error).message})`;
      return;
    }
    for (const entry of entries) {
      if (stopped) return;
      if (isLeftOut(entry.name)) continue;
      const path = join(dir, entry.name);
      if (entry.isDirectory()) await (isRepository(path) ? list(path) : walk(path));
      else if (entry.isFile() && entry.name.endsWith('.ents')) add(path);
    }
  };
  for (const folder of folders) {
    if (stopped) break;
    const dir = folder.startsWith('file:') ? pathFor(folder) : null;
    if (dir) await (repositoryOf(dir) ? list(dir) : walk(dir));
    else incomplete ??= `${folder} is not a folder of this computer's`;
  }
  const uris = [...found];
  return incomplete ? { uris, incomplete } : { uris };
}

const isLeftOut = (name: string) => name.startsWith('.') || name === 'node_modules';

// What git lists in a folder of a repository: the files it has and the new
// ones it doesn't ignore, and the repositories in it, whose files are theirs
// to list (clones, and submodules, which .gitmodules names). Null where git
// gives no list: there is no git, it refuses the repository, or it ignores
// the folder itself, which is then asked for all the same.
async function listedByGit(dir: string): Promise<{ files: string[]; repositories: string[]; incomplete?: string } | null> {
  const top = repositoryOf(dir);
  const listed = await git(dir, ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', '*.ents', '*/']);
  if (!top || !listed) return null;
  const inner = new Set<string>();
  const files: string[] = [];
  for (const name of listed.stdout.split('\0')) {
    if (name === '' || name.split('/').some(isLeftOut)) continue;
    const path = join(dir, name);
    if (name.endsWith('/')) inner.add(resolve(path));
    // (git lists a file it has that is deleted, and a link as a file)
    else if (lstatSync(path, { throwIfNoEntry: false })?.isFile()) files.push(path);
  }
  if (files.length === 0 && inner.size === 0 && dir !== top && (await git(dir, ['check-ignore', '-q', '.']))) return null;
  for (const [, name] of ((await readSource(join(top, '.gitmodules'))) ?? '').matchAll(/^\s*path\s*=\s*(.+?)\s*$/gm)) {
    const path = join(top, name);
    const within = relative(dir, path);
    if (within !== '' && !isAbsolute(within) && !within.split(/[\\/]/).some((part) => part === '..' || isLeftOut(part)) && isRepository(path)) inner.add(path);
  }
  const unread = /could not open directory '(.*?)\/?'/.exec(listed.stderr)?.[1];
  return { files, repositories: [...inner], ...(unread !== undefined ? { incomplete: `${join(dir, unread)} could not be read` } : {}) };
}

// What a git command prints in a folder, or null where it fails. The
// repository may be one that was only opened to be read, so git runs no
// program its configuration names (core.fsmonitor), and is not looked for in
// the folder the command is run in, as Windows does first. The variables of a
// git hook name the hook's repository, not this folder's.
function git(dir: string, args: string[]): Promise<{ stdout: string; stderr: string } | null> {
  const { GIT_DIR: _dir, GIT_WORK_TREE: _tree, GIT_INDEX_FILE: _index, ...env } = process.env;
  return new Promise((done) => {
    execFile(
      'git',
      ['-C', dir, '-c', 'core.fsmonitor=false', ...args],
      { cwd: dirname(process.execPath), env: { ...env, LC_ALL: 'C' }, maxBuffer: 2 ** 28, windowsHide: true },
      (error, stdout, stderr) => done(error ? null : { stdout, stderr }),
    );
  });
}

// Whether a folder is a repository's: its .git is a folder with a HEAD, as
// git has it (an empty one is none), or in a worktree, a file
function isRepository(dir: string): boolean {
  const git = join(dir, '.git');
  try {
    return existsSync(join(git, 'HEAD')) || statSync(git).isFile();
  } catch {
    return false;
  }
}

// The repository that holds a folder, or null
function repositoryOf(folder: string): string | null {
  for (let dir = folder; ; dir = dirname(dir)) {
    if (isRepository(dir)) return dir;
    if (dir === dirname(dir)) return null;
  }
}

// The folder a file's names are looked for in: the repository that holds
// the file, or the file's own folder
export function folderOf(file: string): string {
  const own = dirname(resolve(file));
  return repositoryOf(own) ?? own;
}

// The names a file on disk shares, with the URI of each import's file
export const sharedOnDisk = (module: Parameters<typeof sharedNames>[0], check: Parameters<typeof sharedNames>[1], text: string, path: string): SharedName[] =>
  sharedNames(module, check, text, uriOf(path), (spec) => uriOf(resolveModulePath(spec, path)));

// The files of the folder of a file. Where they could not all be listed,
// `incomplete` is told why.
export function filesAround(file: string, incomplete: (why: string) => void): Files {
  const texts = new Map<string, Promise<string | null>>();
  const read = (uri: string) => {
    const path = pathFor(uri);
    const text = texts.get(uri) ?? (path ? readSource(path) : Promise.resolve(null));
    texts.set(uri, text);
    return text;
  };
  return {
    read,
    async list() {
      const found = await sourceFiles([uriOf(folderOf(file))]);
      if (found.incomplete) incomplete(found.incomplete);
      return found.uris.sort();
    },
    async shared(uri) {
      const [path, text] = [pathFor(uri), await read(uri)];
      const alone = text === null ? null : checkedAlone(text);
      if (!path || text === null || !alone) return [];
      const load = importsAlone(alone.module) ? await loadModule(path, { includeTests: true, readFile: (p) => read(uriOf(p)) }) : null;
      const check = load?.errors.length === 0 ? typecheckProgram(load.modules, load.entry.path, { includeTests: true }).results.get(load.entry.path) : undefined;
      return check ? sharedOnDisk(check.module, check, text, path) : sharedOnDisk(alone.module, alone.check, text, path);
    },
    async fields(uri) {
      const path = pathFor(uri);
      const load = path ? await loadModule(path, { includeTests: true, readFile: (p) => read(uriOf(p)) }) : null;
      if (!load || load.errors.length > 0) return null;
      return fieldsOf(typecheckProgram(load.modules, load.entry.path, { includeTests: true }), new Map([...load.modules].map(([p, m]) => [p, m.source])));
    },
  };
}
