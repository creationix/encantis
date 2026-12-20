// The files documents are of: the path of a document's URI, as the loader
// names the file, and the URI of a path.

import * as nodePath from 'path';
import { realPathOf } from '@encantis/compiler/loader';

// The path the loader names a document's file by: a file's path (pathOf),
// or for a document of another file system (a web editor's, vscode-vfs://),
// the path of its URI, where the URI has one. Null for a document of no
// file (untitled:).
// It is resolved, as the loader resolves the paths it is given and those it
// makes: on Windows it gets the drive of the current directory, which the
// URI made from it again does not have.
export function pathFor(uri: string, paths: Paths = nodePath): string | null {
  if (uri.startsWith('file:')) return pathOf(uri, paths);
  try {
    const url = new URL(uri);
    return url.pathname.startsWith('/') ? paths.resolve(decodeURIComponent(url.pathname)) : null;
  } catch {
    return null;
  }
}

// The URI of a path the loader made, on the file system of a document
export function uriFor(path: string, near: string, paths: Paths = nodePath): string {
  if (near.startsWith('file:')) return uriOf(path, paths);
  const url = new URL(near);
  const slashed = paths.sep === '\\' ? path.replace(/^[A-Za-z]:/, '').replace(/\\/g, '/') : path;
  return `${url.protocol}//${url.host}${slashed.split('/').map(encodeURIComponent).join('/')}`;
}

// Whether two documents are on one file system: of the same scheme and host
export function sameFileSystem(a: string, b: string): boolean {
  if (a.startsWith('file:') || b.startsWith('file:')) return a.startsWith('file:') && b.startsWith('file:');
  try {
    const x = new URL(a);
    const y = new URL(b);
    return x.protocol === y.protocol && x.host === y.host;
  } catch {
    return false;
  }
}

// What the paths of files are on the platform the server runs on: path's
// own, or path.win32 or path.posix to see what they are on another.
export type Paths = Pick<typeof nodePath, 'resolve' | 'sep'>;

// The path of the file a file: URI names, as the loader names that file
// (path.resolve), or null for a document that is no file. Compared with the
// paths the loader asks for and names modules by, it is the same string for
// the same file. On Windows it has its drive, and the drive letter is in
// lower case, as VS Code writes it (file:///d%3A/...), whichever case the
// URI has; a URI with a host is a UNC path.
export function pathOf(uri: string, paths: Paths = nodePath): string | null {
  if (!uri.startsWith('file://')) return null;
  let path: string;
  let host: string;
  try {
    const url = new URL(uri);
    path = decodeURIComponent(url.pathname);
    host = url.host === 'localhost' ? '' : url.host;
  } catch {
    return null;
  }
  if (paths.sep === '\\') {
    if (host) path = `//${host}${path}`;
    else if (/^\/[A-Za-z]:/.test(path)) path = path.slice(1);
  } else if (host) {
    return null;
  }
  return paths.resolve(path).replace(/^[A-Z]:/, drive => drive.toLowerCase());
}

// The file: URI of a path the loader made, each part of it encoded (a # or
// a ? is part of a name, not the start of a fragment or a query)
export function uriOf(path: string, paths: Paths = nodePath): string {
  const slashed = paths.sep === '\\' ? path.replace(/\\/g, '/') : path;
  const encode = (parts: string[]) => parts.map(part => (/^[A-Za-z]:$/.test(part) ? part : encodeURIComponent(part))).join('/');
  if (paths.sep === '\\' && slashed.startsWith('//')) {
    const [host, ...rest] = slashed.slice(2).split('/');
    return `file://${host}/${encode(rest)}`;
  }
  return `file://${slashed.startsWith('/') ? '' : '/'}${encode(slashed.split('/'))}`;
}

// A file by its real path, its symbolic links resolved; a document of no
// file by its URI
export function fileOf(uri: string): string {
  const path = pathFor(uri);
  return path ? (realPathOf(path) ?? path) : uri;
}
