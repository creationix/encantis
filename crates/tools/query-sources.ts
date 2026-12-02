// Keeps every module source the TypeScript tests parse, each as a file of
// target/oracle/sources, for query-oracle.ts to ask its questions of them too:
// the tests of the editor modules hold the cases the repository's own files
// have none of (refused values, clashing variants, nested functions of
// generics, modules with errors).
//
//   bun test --preload ./crates/tools/query-sources.ts packages/compiler/queries.test.ts packages/compiler/meta.test.ts ...
//   bun crates/tools/query-oracle.ts --extra target/oracle/sources
import { mock } from 'bun:test'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import * as real from '../../packages/compiler/parser'
import * as loader from '../../packages/compiler/loader'

const out = resolve(import.meta.dir, '../../target/oracle/sources')
mkdirSync(out, { recursive: true })
const seen = new Set<string>()
// Taken before the module is replaced: afterwards `real.parse` is the one below
const original = { ...real }
const parse: typeof real.parse = (source, options) => {
  if ((options?.startRule ?? 'Module') === 'Module' && typeof source === 'string' && !seen.has(source)) {
    seen.add(source)
    const hash = new Bun.CryptoHasher('sha256').update(source).digest('hex').slice(0, 12)
    writeFileSync(join(out, `${hash}.ents`), source)
  }
  return original.parse(source, options)
}
mock.module(resolve(import.meta.dir, '../../packages/compiler/parser.ts'), () => ({ ...original, parse }))

// A program a test loads from files of its own (a `readFile` it gives the
// loader) is kept whole, each of its files at its path under
// target/oracle/programs/<hash>, where its imports find each other.
const programs = resolve(import.meta.dir, '../../target/oracle/programs')
const loading = { ...loader }
const loadModule: typeof loader.loadModule = async (entryPath, options) => {
  const load = await loading.loadModule(entryPath, options)
  if (options?.readFile && load.errors.length === 0) {
    const text = [...load.modules].map(([path, m]) => `${path}\n${m.source}`).join('\n\0')
    const hash = new Bun.CryptoHasher('sha256').update(text).digest('hex').slice(0, 12)
    for (const [path, m] of load.modules) {
      const at = join(programs, hash, path)
      mkdirSync(resolve(at, '..'), { recursive: true })
      writeFileSync(at, m.source)
    }
  }
  return load
}
mock.module(resolve(import.meta.dir, '../../packages/compiler/loader.ts'), () => ({ ...loading, loadModule }))
