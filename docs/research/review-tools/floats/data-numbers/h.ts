// Shared harness: check a single-module source at a root; compile it when it checks.
// Roots by name from the environment: ROOT_OLD, ROOT_NEW, ROOT_MAIN (encantis checkouts); any other name is a path.
export const ROOTS: Record<string, string> = Object.fromEntries(Object.entries({ old: process.env.ROOT_OLD, new: process.env.ROOT_NEW, main: process.env.ROOT_MAIN }).filter(([, v]) => v)) as Record<string, string>
const cache: Record<string, any> = {}
export async function mods(root: string) {
  if (cache[root]) return cache[root]
  const r = ROOTS[root] ?? root
  cache[root] = {
    parse: (await import(`${r}/packages/compiler/parser.ts`)).parse,
    checker: await import(`${r}/packages/compiler/checker.ts`),
    codegen: await import(`${r}/packages/compiler/codegen.ts`),
  }
  return cache[root]
}
export const lc = (src: string, off: number) => { const b = src.slice(0, off).split('\n'); return `${b.length}:${b[b.length - 1].length + 1}` }
export async function run(root: string, src: string, opts: { wat?: boolean } = {}) {
  const m = await mods(root)
  const path = '/x/m.ents'
  const p = m.parse(src, { filePath: path })
  if (p.errors.length) return { parse: p.errors.map((e: any) => e.message.split('\n')[0]) }
  try {
    const modules = new Map([[path, { path, source: src, module: p.module }]])
    const c = m.checker.typecheckProgram(modules, path, { includeTests: true })
    const errs: string[] = []
    for (const [, res] of c.results) for (const e of res.errors) errs.push(`${lc(src, e.offset)} ${e.message}`)
    if (errs.length || opts.wat === false) return { errs }
    try { return { errs, wat: m.codegen.programToWat(modules, c.results, path) } } catch (e) { return { errs, watThrow: String(e).slice(0, 300) } }
  } catch (e) { return { throw: String(e).slice(0, 300) } }
}
let wabtP: any = null
export async function instantiate(wat: string) {
  if (!wabtP) wabtP = await (await import(`${ROOTS.new ?? '.'}/node_modules/wabt/index.js`)).default()
  const mod = wabtP.parseWat('x.wat', wat, { multi_value: true, bulk_memory: true, mutable_globals: true, sign_extension: true, sat_float_to_int: true })
  mod.validate()
  const { buffer } = mod.toBinary({})
  mod.destroy()
  const imports: any = new Proxy({}, { get: () => new Proxy({}, { get: () => () => 0 }) })
  const { instance } = await WebAssembly.instantiate(buffer, imports).catch(async () => WebAssembly.instantiate(buffer, {}))
  return instance.exports as any
}
