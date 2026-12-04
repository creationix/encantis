import { parse } from './parser'
import type { Module, ImportDecl, TestDecl } from './ast'
import { realpathSync } from 'fs'
import { basename, resolve, dirname } from 'path'

export interface LoadedModule {
  path: string
  source: string
  module: Module
}

export interface LoadError {
  message: string
  filePath: string
  importedFrom?: string
}

export interface LoadResult {
  entry: LoadedModule
  modules: Map<string, LoadedModule>
  errors: LoadError[]
}

function isSourceImport(modulePath: string): boolean {
  return modulePath.startsWith('./') || modulePath.startsWith('../') || modulePath.startsWith('/')
}

// The path of the module an import names: the path the loader read its file
// by, where it read it by another path first
function resolveModulePath(importPath: string, fromFile: string): string {
  const resolved = importedPath(importPath, fromFile)
  return sameFile.get(resolved) ?? resolved
}

function importedPath(importPath: string, fromFile: string): string {
  const resolved = resolve(dirname(fromFile), importPath)
  return resolved.endsWith('.ents') ? resolved : `${resolved}.ents`
}

// The paths that name a file the loader last read by another path first (a
// symbolic link, a folder reached two ways), with that path: each file is one
// module, however its importers write its path (reference 7.1).
const sameFile = new Map<string, string>()

// The path of a file with its symbolic links resolved, or null where there is
// none to read (or no file system, in a browser)
export function realPathOf(path: string): string | null {
  try {
    return realpathSync(path)
  } catch {
    return null
  }
}

// The imports of other source files a module has, with those of its tests
// where they are included
export function getSourceImports(mod: Module, includeTests?: boolean): ImportDecl[] {
  const imports: ImportDecl[] = []
  function collect(decls: readonly { kind: string }[]) {
    for (const d of decls) {
      if (d.kind === 'ImportDecl' && isSourceImport((d as ImportDecl).module)) {
        imports.push(d as ImportDecl)
      } else if (includeTests && d.kind === 'TestDecl') {
        collect((d as TestDecl).children)
      }
    }
  }
  collect(mod.decls)
  return imports
}

export interface LoadOptions {
  includeTests?: boolean
  // Reads a source file: its text, or null where there is no such file. The
  // file system by default; the editor reads the documents it has open, and
  // where it has no file system, only those. A file is asked for by the path
  // the loader names it by, as path.resolve makes it (on Windows with a drive
  // and backslashes).
  readFile?: (path: string) => Promise<string | null>
  // The path of a file with its symbolic links resolved, or null: two paths
  // with the same one are one module. The file system's by default.
  realPath?: (path: string) => string | null
}

async function readFromDisk(path: string): Promise<string | null> {
  const file = Bun.file(path)
  return (await file.exists()) ? file.text() : null
}

export async function loadModule(entryPath: string, options?: LoadOptions): Promise<LoadResult> {
  const absEntry = resolve(entryPath)
  const modules = new Map<string, LoadedModule>()
  const errors: LoadError[] = []
  const readFile = options?.readFile ?? readFromDisk
  const realPath = options?.realPath ?? realPathOf
  // The path each file was first read by, by its real path
  const byRealPath = new Map<string, string>()

  async function load(requested: string, importedFrom: string | undefined, chain: Set<string>): Promise<boolean> {
    const real = realPath(requested)
    const first = real === null ? undefined : byRealPath.get(real)
    if (real !== null && first === undefined) byRealPath.set(real, requested)
    if (first !== undefined && first !== requested) sameFile.set(requested, first)
    else sameFile.delete(requested)
    const filePath = first ?? requested
    if (chain.has(filePath)) {
      const cycle = [...chain, filePath].map(p => basename(p)).join(' → ')
      errors.push({
        message: `Import cycle detected: ${cycle}`,
        filePath,
        importedFrom,
      })
      return false
    }

    if (modules.has(filePath)) return true

    const source = await readFile(filePath)
    if (source === null) {
      errors.push({
        message: `Module not found: ${filePath}`,
        filePath,
        importedFrom,
      })
      return false
    }

    const result = parse(source, { filePath })

    if (result.errors.length > 0 || !result.module) {
      for (const err of result.errors) {
        errors.push({
          message: err.message,
          filePath,
          importedFrom,
        })
      }
      return false
    }

    const loaded: LoadedModule = { path: filePath, source, module: result.module }
    modules.set(filePath, loaded)

    const nextChain = new Set(chain)
    nextChain.add(filePath)

    for (const imp of getSourceImports(result.module, options?.includeTests)) {
      const depPath = importedPath(imp.module, filePath)
      await load(depPath, filePath, nextChain)
    }

    return true
  }

  await load(absEntry, undefined, new Set())

  const entry = modules.get(absEntry)
  if (!entry) {
    return { entry: { path: absEntry, source: '', module: { kind: 'Module', decls: [], span: { start: 0, end: 0 } } }, modules, errors }
  }

  return { entry, modules, errors }
}

export { isSourceImport, resolveModulePath }
