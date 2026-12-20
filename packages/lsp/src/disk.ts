// The source files on disk: what `encantis lsp` reads of a workspace, and
// what `encantis references` and `rename` look in, the folder of a file.

import { type Dirent, existsSync, statSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { resolveModulePath } from '@encantis/compiler/loader';
import { pathFor, uriOf } from './paths';
import type { FoundFiles } from './serve';
import { checkedAlone, type Files, type SharedName, sharedNames } from './shared';

// More files than a workspace of source has: past this many, the rest are
// not looked for.
const MOST_FILES = 10000;

export const readSource = (path: string): Promise<string | null> => readFile(path, 'utf8').catch(() => null);

// The URIs of the .ents files in the folders (file: URIs) and the folders in
// them, except hidden folders (.git) and node_modules. Links are not
// followed, so a link to a folder that holds it ends no walk. Where the
// listing is not all of them, it says why: a folder it could not read, or
// more files than `most`, after which it stops.
export async function sourceFiles(folders: string[], most = MOST_FILES): Promise<FoundFiles> {
  const uris: string[] = [];
  let incomplete: string | undefined;
  let stopped = false;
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
      if (entry.name.startsWith('.') || entry.name === 'node_modules') continue;
      const path = join(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.isFile() && entry.name.endsWith('.ents')) {
        if (uris.length === most) {
          incomplete ??= `there are more than ${most} .ents files, and the rest were not looked for`;
          stopped = true;
          return;
        }
        uris.push(uriOf(path));
      }
    }
  };
  for (const folder of folders) {
    if (stopped) break;
    const dir = folder.startsWith('file:') ? pathFor(folder) : null;
    if (dir) await walk(dir);
    else incomplete ??= `${folder} is not a folder of this computer's`;
  }
  return incomplete ? { uris, incomplete } : { uris };
}

// The folder a file's names are looked for in: the repository that holds
// the file, or the file's own folder. A repository's .git is a folder with a
// HEAD, as git has it (an empty one is none), or in a worktree, a file.
export function folderOf(file: string): string {
  const own = dirname(resolve(file));
  for (let dir = own; ; dir = dirname(dir)) {
    const git = join(dir, '.git');
    if (existsSync(join(git, 'HEAD')) || (statSync(git, { throwIfNoEntry: false })?.isFile() ?? false)) return dir;
    if (dir === dirname(dir)) return own;
  }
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
      return path && text !== null && alone ? sharedOnDisk(alone.module, alone.check, text, path) : [];
    },
  };
}
