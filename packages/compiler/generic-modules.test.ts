// A generic and its callers behave the same however they are split into
// modules (reference 8.8): the same errors, where they are the same, and the
// same wasm as in one module (#671).

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import type * as AST from './ast'
import { typecheck, typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { NAME, repositoryFunctions, rolls, SIZED, variant } from './generic-variants'
import { parse } from './parser'
import { granted } from './types'
import { wasmOfWat } from './test-utils'

type Checked = { errors: { path: string; offset: number; message: string }[]; wat: () => string }

const pathOf = (name: string) => resolve(`/p/${name}.ents`)

// A program of these files, by name, whose entry is main
function program(files: Record<string, string>): Checked | null {
  const modules = new Map<string, { path: string; module: AST.Module; source: string; imports: string[] }>()
  for (const [name, source] of Object.entries(files)) {
    const parsed = parse(source)
    if (parsed.errors.length > 0) return null
    modules.set(pathOf(name), { path: pathOf(name), module: parsed.module as AST.Module, source, imports: name === 'main' && files.lib ? [pathOf('lib')] : [] })
  }
  const check = typecheckProgram(modules, pathOf('main'), { includeTests: false })
  return {
    errors: [...check.results].flatMap(([path, result]) => result.errors.map((e) => ({ path, offset: e.offset, message: e.message }))),
    wat: () => programToWat(modules as never, check.results, pathOf('main')),
  }
}

function errorsOf(source: string): number {
  const parsed = parse(source)
  return parsed.errors.length || typecheck(parsed.module as AST.Module, { source }).errors.length
}

// What a program says in the module of the generics and in that of their
// callers. The module of a call is also told of an error of another module's
// instance (8.8), which one module says once.
const TOLD = /cannot be (instantiated|applied): /
function saidSplit(lib: string, main: string): { lib: string[]; main: string[]; checked: Checked } | null {
  const checked = program({ lib, main })
  if (!checked) return null
  const of = (path: string) => checked.errors.filter((e) => e.path === path && !TOLD.test(e.message)).map((e) => e.message).sort()
  return { lib: of(pathOf('lib')), main: of(pathOf('main')), checked }
}
function saidWhole(lib: string, callers: string): { lib: string[]; main: string[]; checked: Checked } | null {
  const checked = program({ main: `${lib}\n${callers}` })
  if (!checked) return null
  const of = (inLib: boolean) => checked.errors.filter((e) => e.offset <= lib.length === inLib).map((e) => e.message).sort()
  return { lib: of(true), main: of(false), checked }
}

// The text of a source with these edits, each of which starts where none of
// the others is
function edited(source: string, edits: { from: number; to: number; text: string }[]): string {
  return [...edits].sort((a, b) => b.from - a.from).reduce((text, e) => text.slice(0, e.from) + e.text + text.slice(e.to), source)
}

// A source with one generic function, split from calls of it made for it: one
// in a generic, which passes its own parameters on, and one that gives them.
// Null where there is nothing of the kind to split.
function split(source: string, name: string, given: Map<string, string>, inferred: boolean): { lib: string; whole: string; imports: string; callers: string } | null {
  const module = parse(source).module as AST.Module
  const items = module.decls.map((d) => ({ decl: d, item: (d.kind === 'ExportDecl' ? d.item : d) as AST.Declaration }))
  // (an enum is its module's own, and a type is not imported)
  if (items.some(({ item }) => item.kind === 'EnumDecl')) return null
  const found = items.find(({ item }) => item.kind === 'FuncDecl' && item.ident === name)
  if (!found) return null
  const decl = found.item as AST.FuncDecl
  const text = (n: { span: { start: number; end: number } }) => source.slice(n.span.start, n.span.end)
  const fields = decl.signature.input.kind === 'CompositeType' ? decl.signature.input.fields : []
  if (fields.some((f) => f.ident === null)) return null
  const output = decl.signature.output.kind === 'CompositeType' && decl.signature.output.fields.length === 0 ? '' : ` -> ${text(decl.signature.output)}`
  const params = fields.map((f) => `${f.comptime ? 'comptime ' : ''}${f.ident}: ${text(f.type)}`)

  // Only the callers are exported, and what is imported
  const lib: { from: number; to: number; text: string }[] = []
  const whole: typeof lib = []
  for (const { decl: d, item } of items) {
    const exported = d.kind === 'ExportDecl' && ['FuncDecl', 'GlobalDecl', 'TypeFuncDecl'].includes(item.kind)
    const from = d.span.start
    const to = exported ? item.span.start : from
    if (exported) whole.push({ from, to, text: '' })
    const shared = item === decl || item.kind === 'TypeFuncDecl'
    if (exported || shared) lib.push({ from, to, text: shared ? 'export ' : '' })
  }
  const imported = items.flatMap(({ item }) => (item.kind === 'TypeFuncDecl' ? [`  "${item.ident}" func ${item.ident}(${item.params.map((p) => `comptime ${p.ident}: ${text(p.type)}`).join(', ')}) -> type`] : []))
  const copied = items.flatMap(({ item }) => (item.kind === 'TypeDecl' || item.kind === 'DefDecl' ? [text(item)] : []))
  const call = (args: string[]) => (output ? `${output} => ${name}(${args.join(', ')})` : ` { ${name}(${args.join(', ')}) }`)
  // (nor is data, which a length of the signature may measure)
  const data = new Set(items.flatMap(({ item }) => (item.kind === 'DataDecl' ? [item.ident] : [])))
  if ([...params, output, ...copied].join(' ').match(/[A-Za-z_]\w*/g)?.some((word) => data.has(word))) return null
  const passed = fields.filter((f) => !(inferred && f.comptime)).map((f) => f.ident as string)
  const comptime = fields.filter((f) => f.comptime).map((f) => f.ident as string)
  const put = (t: string, names: string[]) => t.replace(/[A-Za-z_]\w*/g, (word) => (names.includes(word) ? given.get(word) as string : word))
  const callers = [`func outer_1(${params.join(', ')})${call(passed)}`]
  // One that says nothing of the size it passes on: its own types have the
  // number (#671)
  const made = [NAME, SIZED].filter((n) => comptime.includes(n))
  const plainer = fields.map((f) => `${f.comptime ? 'comptime ' : ''}${f.ident}: ${f.comptime ? text(f.type) : put(text(f.type), made)}`)
  if (made.length > 0) callers.push(`func outer_2(${plainer.join(', ')})${call(passed).replace(output, put(output, made))}`)
  if (comptime.every((c) => given.has(c))) {
    const args = fields.map((f) => (f.comptime ? given.get(f.ident as string) as string : f.ident as string))
    const written = fields.filter((f) => !f.comptime).map((f) => `${f.ident}: ${put(text(f.type), comptime)}`).join(', ')
    for (const [i, callee] of [name, 'outer_1', ...(made.length > 0 ? ['outer_2'] : [])].entries()) {
      const result = put(output, comptime)
      callers.push(`export func caller_${i + 1}(${written})${result}${output ? ` => ${callee}(${args.join(', ')})` : ` { ${callee}(${args.join(', ')}) }`}`)
    }
  }
  return {
    lib: edited(source, lib),
    whole: edited(source, whole),
    imports: `import "./lib" (\n${[...imported, `  "${name}" func ${name}(${params.join(', ')})${output}`].join('\n')}\n)\n${copied.join('\n')}`,
    callers: callers.join('\n'),
  }
}

// A generic that passes its parameters on to another module's
describe('a generic given the parameters of a generic of another module', () => {
  const cases: [string, string, string, string, { lib?: string[]; main?: string[] }?][] = [
    ['sizeof(T) in its signature (#671)',
      'export func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8 => x as *[sizeof(T)]u8',
      '"sized" func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8',
      'func first(comptime T: type, x: *T) -> u8 { let s = sized(x)\nreturn s[0] }\nexport func run(x: *u32) -> u8 => first(x)'],
    ['sizeof(T) in a generic type',
      'export func Bytes(comptime T: type) -> type => (of: [sizeof(T)]u8)',
      '"Bytes" func Bytes(comptime T: type) -> type',
      'func first(comptime T: type, x: *Bytes(T)) -> u8 => x.of[0]\nexport func run(x: *Bytes(u32)) -> u8 => first(u32, x)'],
    ['a length that a sample makes illegal',
      'export func cut(comptime T: type, x: *T) -> *[sizeof(T) - 9]u8 => x as *[sizeof(T) - 9]u8',
      '"cut" func cut(comptime T: type, x: *T) -> *[sizeof(T) - 9]u8',
      'func first(comptime T: type, x: *T) -> u8 { let s = cut(x)\nreturn s[0] }\nexport func run(x: *[12]u8) -> u8 => first(x)'],
    ['a length that is a number',
      'export func cut(comptime n: u32, p: *[n]u8) -> *[n - 9]u8 => p as *[n - 9]u8',
      '"cut" func cut(comptime n: u32, p: *[n]u8) -> *[n - 9]u8',
      'func first(comptime m: u32, p: *[m]u8) -> u8 => cut(p)[0]\nexport func run(x: *[12]u8) -> u8 => first(x)'],
    ['a function parameter, for a generic type',
      'export func Set(comptime K: type, comptime hash: (K) -> u32) -> type => (len: u32, keys: [*]mut K)\nexport func at(comptime K: type, comptime hash: (K) -> u32, s: *Set(K, hash), k: K) -> u32 => hash(k) & s.len',
      '"Set" func Set(comptime K: type, comptime hash: (K) -> u32) -> type\n"at" func at(comptime K: type, comptime hash: (K) -> u32, s: *Set(K, hash), k: K) -> u32',
      'func slot(comptime K: type, comptime hash: (K) -> u32, s: *Set(K, hash), k: K) -> u32 => at(K, hash, s, k)\nfunc same(k: u32) -> u32 => k\nexport func run(s: *Set(u32, same), k: u32) -> u32 => slot(u32, same, s, k)'],
    ['a range that a sample leaves no values',
      'export func last(comptime T: type, i: u32#(8 - sizeof(T))) -> u32 => i + sizeof(T)',
      '"last" func last(comptime T: type, i: u32#(8 - sizeof(T))) -> u32',
      'func pass(comptime T: type, i: u32#(8 - sizeof(u8))) -> u32 => last(T, i)\nexport func run(i: u32#7) -> u32 => pass(u8, i)'],
    ['a mistake in the caller',
      'export func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8 => x as *[sizeof(T)]u8',
      '"sized" func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8',
      'func first(comptime T: type, x: *T) -> bool => sized(x)[0]',
      { main: ['cannot assign u8 to bool'] }],
    ['a mistake in the generic',
      'export func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8 => x',
      '"sized" func sized(comptime T: type, x: *T) -> *[sizeof(T)]u8',
      'func first(comptime T: type, x: *T) -> u8 { let s = sized(x)\nreturn s[0] }\nexport func run(x: *u32) -> u8 => first(x)',
      { lib: ['cannot assign *T to *[sizeof(T)]u8'] }],
    ['a type that nothing declares in the generic type',
      'export func Bad(comptime T: type) -> type => (a: Missing, b: T)',
      '"Bad" func Bad(comptime T: type) -> type',
      'func first(comptime T: int, p: *Bad(T), x: *T) -> u32 => x.u8.len',
      { lib: ["unknown type 'Missing'"] }],
  ]
  for (const [name, lib, imports, callers, { lib: inLib = [], main: inMain = [] } = {}] of cases) {
    test(name, async () => {
      const says = () => [saidSplit(lib, `import "./lib" (\n${imports}\n)\n${callers}`), saidWhole(lib.replace(/^export /gm, ''), callers)]
      // (and without the sample numbers, as generic-numbers.test.ts does)
      granted.alone = true
      try {
        for (const said of says()) expect([said?.lib, said?.main]).toEqual([inLib, inMain])
      } finally {
        granted.alone = false
      }
      const [two, one] = says()
      expect([two?.lib, two?.main]).toEqual([inLib, inMain])
      expect([one?.lib, one?.main]).toEqual([inLib, inMain])
      if (!two || !one || inLib.length + inMain.length > 0) return
      expect(Buffer.from(await wasmOfWat(two.checked.wat())).equals(Buffer.from(await wasmOfWat(one.checked.wat())))).toBe(true)
    })
  }

  test('a count loop over a global reads it the same', async () => {
    const lib = 'global count: u32 = 4\nexport func sum(x: u32) -> u32 { let t = x\nfor i in count { t += i }\nreturn t }'
    const callers = 'export func run(x: u32) -> u32 => sum(x)'
    const two = saidSplit(lib, `import "./lib" (\n"sum" func sum(x: u32) -> u32\n)\n${callers}`)
    const one = saidWhole(lib.replace(/^export /gm, ''), callers)
    expect(two?.checked.wat().replaceAll('$lib$', '$')).toBe(one?.checked.wat() as string)
  })
})

describe('a generic of the repository and its callers in two modules', () => {
  const count = Number(process.env.GENERIC_SPLITS ?? 60)
  test('say and compile to what they do in one', async () => {
    const roll = rolls(Number(process.env.GENERIC_SPLITS_SEED ?? 11))
    const functions = repositoryFunctions()
    const [apart, tried]: [string[], Record<string, number>] = [[], { made: 0, wrong: 0, bytes: 0, generic: 0 }]
    for (let misses = 0; tried.made < count && misses < count * 20; ) {
      const { at, source, decl } = functions[roll(functions.length)]
      const of = ((decl.signature.input as AST.CompositeType).fields ?? []).filter((f) => f.comptime)
      // A generic there is as it is written, or any function with a number
      const kind = of.length > 0 && roll(2) === 0 ? null : variant(source, decl, roll, { sized: roll(2) === 0, signature: roll(2) === 0 })
      const generic = kind ? kind.generic : source
      if ((!kind && of.length === 0) || decl.ident === null || (kind && roll(4) > 0 && errorsOf(kind.byHand) > 0)) {
        misses++
        continue
      }
      const given = new Map<string, string>()
      for (const f of of) {
        const type = f.type as { kind: string; class?: string }
        const text = source.slice(f.type.span.start, f.type.span.end)
        if (type.kind === 'TypeType') given.set(f.ident as string, text === 'float' ? 'f32' : ['u32', 'u64', 'u8'][roll(3)])
        else if (/^[uif]\d+$/.test(text)) given.set(f.ident as string, `(${['4', '4', '1', '9'][roll(4)]}:${text})`)
      }
      if (kind) {
        // (0 - 1 wraps: an array of 4294967295 in a struct is compiled element
        // by element)
        const least = /_1\)? - 1/.test(generic) ? 1n : 0n
        const value = [kind.value, kind.value, kind.value, kind.value + 1n, least][roll(5)]
        given.set(NAME, `(${value}:${kind.type})`)
        given.set(SIZED, `[${value}]u8`)
      }
      const parts = split(generic, decl.ident, given, roll(kind ? 6 : 2) === 0)
      const two = parts && saidSplit(parts.lib, `${parts.imports}\n${parts.callers}`)
      const one = parts && saidWhole(parts.whole, parts.callers)
      if (!parts || !two || !one) {
        misses++
        continue
      }
      tried.made++
      if (!kind) tried.generic++
      const shown = `${at}\n${parts.lib.slice(0, 1500)}\n// main\n${parts.imports}\n${parts.callers}`
      if (JSON.stringify([two.lib, two.main]) !== JSON.stringify([one.lib, one.main])) {
        apart.push(`two: ${JSON.stringify([two.lib, two.main])}\none: ${JSON.stringify([one.lib, one.main])}\n${shown}`)
        continue
      }
      if (one.lib.length + one.main.length > 0) {
        tried.wrong++
        continue
      }
      tried.bytes++
      const [a, b] = [await wasmOfWat(two.checked.wat()), await wasmOfWat(one.checked.wat())]
      if (!Buffer.from(a).equals(Buffer.from(b))) apart.push(`bytes: ${a.length} in two, ${b.length} in one\n${shown}`)
    }
    if (process.env.GENERIC_SPLITS_SHOW) console.log(tried, apart.length)
    expect(apart.slice(0, Number(process.env.GENERIC_SPLITS_SHOW ?? 3)).join('\n\n')).toBe('')
    expect(tried.made).toBe(count)
    expect(tried.wrong).toBeGreaterThan(count / 20)
    expect(tried.bytes).toBeGreaterThan(count / 20)
  }, 60_000 + count * 1000)
})
