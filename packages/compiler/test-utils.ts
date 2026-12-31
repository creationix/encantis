import { loadModule, type LoadResult } from './loader'
import { typecheck, typecheckProgram } from './checker'
import { moduleToWat, programToWat, programToWatWithTests } from './codegen'
import { parse } from './parser'
import { createTestHost } from './test-host'
import { join, resolve } from 'path'
import wabt from 'wabt'

// The WAT of one module given as source text, checked without its tests as
// `encantis compile` does (with `checkHost`, as with --check-host). Throws
// on a parse or check error.
export function watOfSource(source: string, options?: { checkHost?: boolean }): string {
  const parsed = parse(source)
  if (parsed.errors.length > 0 || !parsed.module) {
    throw new Error(`Parse errors:\n${parsed.errors.map(e => e.message).join('\n')}`)
  }
  const check = typecheck(parsed.module, { includeTests: false })
  if (check.errors.length > 0) {
    throw new Error(`Type errors:\n${check.errors.map(e => e.message).join('\n')}`)
  }
  return moduleToWat(parsed.module, check, options)
}

// WAT to a validated binary, with the feature flags the command line uses.
export async function wasmOfWat(wat: string, name = 'test.wat'): Promise<Uint8Array> {
  const w = await wabt()
  const mod = w.parseWat(name, wat, { simd: true, multi_value: true, bulk_memory: true })
  try {
    mod.validate()
    return mod.toBinary({}).buffer
  } finally {
    mod.destroy()
  }
}

// The WAT of a program that is loaded without its tests, as `watOfSource`
export function watOfProgram(load: LoadResult, path: string, options?: { checkHost?: boolean }): string {
  const check = typecheckProgram(load.modules, path, { includeTests: false })
  if (check.errors.length > 0) throw new Error(`Type errors:\n${check.errors.map(e => e.message).join('\n')}`)
  return programToWat(load.modules, check.results, path, options)
}

export async function wasmOfSource(source: string, options?: { checkHost?: boolean }): Promise<Uint8Array> {
  return wasmOfWat(watOfSource(source, options))
}

// Where the files that a test gives as text are, though none is written
const FILES = resolve('/encantis-test')

// Loads the program of `entry` among files given as text, by name
// (`lib.ents`, `x/lib.ents`), as `encantis` loads one from the disk. Nothing
// is written or read there, so a test has no file operation to wait for: one
// waited past its time limit with nothing running (#674).
export async function loadFiles(files: Record<string, string>, options: { includeTests: boolean }, entry = 'main.ents'): Promise<{ load: LoadResult; path: string }> {
  const texts = new Map(Object.entries(files).map(([name, text]) => [join(FILES, name), text]))
  const path = join(FILES, entry)
  const load = await loadModule(path, {
    ...options,
    readFile: async (file) => texts.get(file) ?? null,
    realPath: (file) => (texts.has(file) ? file : null),
  })
  if (load.errors.length > 0) throw new Error(`Load errors:\n${load.errors.map((e) => e.message).join('\n')}`)
  return { load, path }
}

// Builds the program of `entry` among files given as text, with its tests,
// and runs them, as `encantis test` does. Returns the titles of the tests that
// ran and of those that failed, and the WAT. Throws when a module does not
// load, check or validate.
export async function runTestsOfFiles(files: Record<string, string>, options?: { checkHost?: boolean }, entry?: string): Promise<{ ran: string[]; failed: string[]; wat: string }> {
  const { load, path } = await loadFiles(files, { includeTests: true }, entry)
  return runTestsOfProgram(load, path, options)
}

// The same of a program that is loaded with its tests
export async function runTestsOfProgram(load: LoadResult, path: string, options?: { checkHost?: boolean }): Promise<{ ran: string[]; failed: string[]; wat: string }> {
  const check = typecheckProgram(load.modules, path, { includeTests: true })
  if (check.errors.length > 0) throw new Error(`Type errors:\n${check.errors.map((e) => e.message).join('\n')}`)
  const { wat, testExports, testTitles } = programToWatWithTests(load.modules, check.results, path, undefined, options)
  const bytes = await wasmOfWat(wat)
  const module = new WebAssembly.Module(bytes)
  const host = createTestHost(module, () => {}, undefined, bytes)
  const instance = new WebAssembly.Instance(module, host.imports as Bun.WebAssembly.Imports)
  host.attach(instance)
  const failed: string[] = []
  for (const [i, name] of testExports.entries()) {
    try {
      ;(instance.exports[name] as () => void)()
    } catch {
      failed.push(testTitles[i])
    }
  }
  return { ran: testTitles, failed, wat }
}

// The same for one module given as source text. `others` are files beside it,
// by name, that it can import.
export async function runTestsOfSource(source: string, others: Record<string, string> = {}, options?: { checkHost?: boolean }): Promise<{ ran: string[]; failed: string[] }> {
  const { ran, failed } = await runTestsOfFiles({ ...others, 'module.ents': source }, options, 'module.ents')
  return { ran, failed }
}

export async function compileToWasm(entryPath: string): Promise<Uint8Array> {
  const absPath = resolve(entryPath)
  const load = await loadModule(absPath)
  if (load.errors.length > 0) {
    throw new Error(`Load errors in ${entryPath}:\n${load.errors.map(e => e.message).join('\n')}`)
  }

  const check = typecheckProgram(load.modules, absPath, { includeTests: false })
  if (check.errors.length > 0) {
    throw new Error(`Type errors in ${entryPath}:\n${check.errors.map(e => e.message).join('\n')}`)
  }

  const wat = programToWat(load.modules, check.results, absPath)
  const w = await wabt()
  const mod = w.parseWat(entryPath, wat, { simd: true, multi_value: true, bulk_memory: true })
  mod.validate()
  const { buffer } = mod.toBinary({})
  mod.destroy()
  return buffer
}

export async function instantiate(entryPath: string, imports?: Record<string, Record<string, Function | WebAssembly.Global | WebAssembly.Memory | WebAssembly.Table | number>>): Promise<WebAssembly.Instance> {
  const buffer = await compileToWasm(entryPath)
  const module = await WebAssembly.compile(buffer)
  return WebAssembly.instantiate(module, imports)
}
