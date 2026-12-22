import { describe, test, expect } from 'bun:test'
import { loadModule } from '@encantis/compiler/loader'
import { typecheckProgram } from '@encantis/compiler/checker'
import { programToWatWithTests } from '@encantis/compiler/codegen'
import { createTestHost } from '@encantis/compiler/test-host'
import { relative, resolve, sep } from 'path'
import { readdir } from 'fs/promises'
import wabt from 'wabt'

const examplesDir = resolve(import.meta.dir)
// The shared library (lib/) has inline tests too.
const libDir = resolve(import.meta.dir, '../lib')
const repoDir = resolve(import.meta.dir, '..')

async function findEntsFiles(dir: string): Promise<string[]> {
  const files: string[] = []
  for (const entry of await readdir(dir, { withFileTypes: true, recursive: true })) {
    if (entry.name.endsWith('.ents')) {
      files.push(resolve(entry.parentPath, entry.name))
    }
  }
  return files.sort()
}

const entsFiles = [...(await findEntsFiles(examplesDir)), ...(await findEntsFiles(libDir))]

// An example with inline tests that fails to load, check, compile or validate
// registers a failing test instead of being skipped.
function buildFailed(rel: string, stage: string, err: unknown) {
  const message = err instanceof Error ? err.message : String(err)
  describe(rel, () => {
    test('builds', () => {
      throw new Error(`${stage} failed: ${message}`)
    })
  })
}

for (const file of entsFiles) {
  // Named with `/` on every platform, which the checks below go by.
  const rel = relative(file.startsWith(examplesDir) ? examplesDir : repoDir, file).split(sep).join('/')

  const load = await loadModule(file, { includeTests: true })
  const entryMod = load.modules.get(file)
  const hasTests = /^\s*test\s+"/m.test(entryMod?.source ?? (await Bun.file(file).text()))
  if (!hasTests) continue

  if (load.errors.length > 0) {
    buildFailed(rel, 'load', load.errors.map(e => e.message ?? String(e)).join('\n'))
    continue
  }

  const check = typecheckProgram(load.modules, file, { includeTests: true })
  if (check.errors.length > 0) {
    buildFailed(rel, 'check', check.errors.map(e => e.message ?? String(e)).join('\n'))
    continue
  }

  let result: ReturnType<typeof programToWatWithTests>
  try {
    result = programToWatWithTests(load.modules, check.results, file)
  } catch (err) {
    buildFailed(rel, 'codegen', err)
    continue
  }

  const { wat, testExports, testTitles, failureSites } = result
  if (testExports.length === 0) continue

  const w = await wabt()
  let buffer: Uint8Array
  try {
    const wasmModule = w.parseWat(rel, wat, { simd: true, multi_value: true, bulk_memory: true })
    wasmModule.validate()
    buffer = wasmModule.toBinary({}).buffer
    wasmModule.destroy()
  } catch (err) {
    buildFailed(rel, 'wat validation', err)
    continue
  }

  const mod = await WebAssembly.compile(buffer)
  const source = entryMod?.source ?? ''

  describe(rel, () => {
    // Generics exist at compile time only: what they compile to has no
    // function table and no indirect call. The container library and the
    // example that uses it are generics throughout.
    if (rel.startsWith('generics/') || rel.startsWith('containers/') || file.startsWith(libDir)) {
      test('compiles to direct calls only', () => {
        for (const forbidden of ['call_indirect', '(table', '(elem', 'ref.func', 'funcref']) {
          expect(wat).not.toContain(forbidden)
        }
      })
    }
    // The tests of a file run in order on one instance, as `encantis test`
    // runs them (reference 12.3): what one test leaves in a global or in
    // memory is there for the next. A `-t` filter that skips a test also
    // skips what it leaves.
    let failedOffset: number | null = null
    let shared: WebAssembly.Instance | null = null
    const instanceOf = async () => {
      if (!shared) {
        const host = createTestHost(mod, (offset) => { failedOffset = offset }, undefined, buffer)
        shared = await WebAssembly.instantiate(mod, host.imports)
        host.attach(shared)
      }
      return shared
    }
    for (const [t, name] of testExports.entries()) {
      test(testTitles[t], async () => {
        failedOffset = null
        const fn = (await instanceOf()).exports[name] as Function
        // A failed assert traps after it reports where it is
        try {
          fn()
        } catch (err) {
          if (failedOffset === null) throw err
        }
        if (failedOffset !== null) {
          const site = failedOffset < 0 ? failureSites[-failedOffset - 1] : undefined
          if (site) throw new Error(`${site.unset === undefined ? 'Assertion failed' : `'${site.unset}' is read before it is set`} at ${site.path}:${load.modules.get(site.path)?.source.slice(0, site.offset).split('\n').length}`)
          const lines = source.split('\n')
          let line = 1
          let col = 1
          let pos = 0
          while (pos < failedOffset && line <= lines.length) {
            if (pos + lines[line - 1].length + 1 > failedOffset) {
              col = failedOffset - pos + 1
              break
            }
            pos += lines[line - 1].length + 1
            line++
          }
          const srcLine = lines[line - 1]?.trim() ?? ''
          throw new Error(`Assertion failed at ${rel}:${line}: ${srcLine}`)
        }
      })
    }
  })
}
