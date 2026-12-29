// Generics made of the functions of the spec, the reference, lib/ and the
// examples, for the tests that hold generics to the same functions written by
// hand (generic-numbers.test.ts, generic-modules.test.ts).

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import type * as AST from './ast'
import { typecheck } from './checker'
import { parse } from './parser'

const root = join(import.meta.dir, '../..')
// The sources that compile by themselves
function sources(): { at: string; source: string }[] {
  // (a Windows checkout has its own line ends and separators)
  const read = (glob: string) => [...new Bun.Glob(glob).scanSync(root)].map((file) => file.replaceAll('\\', '/')).sort()
    .map((file) => ({ file, text: readFileSync(join(root, file), 'utf8').replaceAll('\r\n', '\n') }))
  const written = [...read('spec/*.md'), ...read('docs/encantis.md')].flatMap(({ file, text }) =>
    [...text.matchAll(/^```ents\n([\s\S]*?)^```/gm)].map((m) => ({ at: `${file}:${text.slice(0, m.index).split('\n').length}`, source: m[1] })))
  const files = [...read('lib/*.ents'), ...read('examples/**/*.ents')].map(({ file, text }) => ({ at: file, source: text }))
  return [...written, ...files].filter(({ source }) => !/^\s*import\s+"\.|import\s+"\.\.?\//m.test(source))
}
export const NAME = 'num_1'
export const SIZED = 'Num_1'
export type Variant = { generic: string; byHand: string; start: number; end: number; shift: number; value: bigint; type: string }
// A function's text with one constant of it, or each that is written the
// same, a number `n` gives: n itself, n - 1 for one more, or n * 1. `sized`:
// the number is the size of a type parameter, sizeof(Num). `signature`: it is
// one of the signature's, where there is one there.
export function variant(source: string, decl: AST.FuncDecl, roll: (below: number) => number, { sized = false, signature = false } = {}): Variant | null {
  const { start, end } = decl.span
  const text = source.slice(start, end)
  const open = /\bfunc\s+[a-z]\w*\s*\(\s*/.exec(text)
  if (!open || decl.ident === null || new RegExp(`\\b${decl.ident}\\b`).test(text.slice(open[0].length + open.index))) return null
  // (a generic's parameters need names, so `func f(u32)` has no generic)
  const input = decl.signature.input
  if (input.kind === 'CompositeType' && input.fields.some((f) => f.ident === null)) return null
  // (not in a comment, a string or a name, and no part of a float)
  const skipped = /\/\/[^\n]*|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[A-Za-z_]\w*|\d[\w]*(?:\.\d[\w]*)?/g
  const found = [...text.matchAll(skipped)].filter((m) => /^\d+$/.test(m[0]) && text[(m.index ?? 0) - 1] !== '.' && Number(m[0]) < 4294967295)
  if (found.length === 0) return null
  const ours = signature ? found.filter((m) => (m.index ?? 0) < decl.signature.span.end - start) : []
  const one = ours.length > 0 ? ours[roll(ours.length)] : found[roll(found.length)]
  const all = roll(3) === 0
  const places = found.filter((m) => m === one || (all && m[0] === one[0]))
  const form = roll(4)
  const value = BigInt(one[0]) + (form === 1 ? 1n : 0n)
  const type = sized ? 'u32' : ['u32', 'u32', 'u32', 'u64', 'u8', 'i32'][roll(6)]
  if (type === 'u8' && value > 255n) return null
  const write = (n: string) => (form === 1 ? `(${n} - 1)` : form === 2 ? `(${n} * 1)` : n)
  const put = (n: string) => {
    let [out, from] = ['', 0]
    for (const m of places) {
      const at = m.index as number
      // u32#8 takes a bound, and 8:u32 has a type of its own
      const typed = /^\s*:\s*[uif]\d/.test(text.slice(at + m[0].length))
      if (typed) return null
      out += text.slice(from, at) + (text[at - 1] === '#' ? `(${write(n)})` : write(n))
      from = at + m[0].length
    }
    return out + text.slice(from)
  }
  const [generic, byHand] = [put(sized ? `sizeof(${SIZED})` : NAME), put(`(${value}:${type})`)]
  if (generic === null || byHand === null) return null
  const at = open.index + open[0].length
  const comma = text.slice(at).startsWith(')') ? '' : ', '
  const declaration = `${generic.slice(0, at)}comptime ${sized ? `${SIZED}: type` : `${NAME}: ${type}`}${comma}${generic.slice(at)}`
  // (a generic is no export of the wasm)
  const before = source.slice(0, start)
  return { generic: before + declaration + source.slice(end), byHand: before + byHand + source.slice(end), start, end: start + declaration.length, shift: start + byHand.length, value, type }
}

// Numbers below what is asked, the same for one seed
export function rolls(seed: number): (below: number) => number {
  let state = seed
  return (below) => {
    state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff
    return (state >>> 8) % below
  }
}

export interface RepositoryFunction {
  at: string
  source: string
  module: AST.Module
  decl: AST.FuncDecl
}

// Each function at the top of a source that compiles by itself
export function repositoryFunctions(): RepositoryFunction[] {
  return sources().flatMap(({ at, source }) => {
    const parsed = parse(source)
    if (parsed.errors.length > 0) return []
    const module = parsed.module as AST.Module
    if (typecheck(module, { source }).errors.length > 0) return []
    return module.decls.flatMap((d) => {
      const decl = d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' ? d.item : d
      return decl.kind === 'FuncDecl' ? [{ at, source, module, decl }] : []
    })
  })
}
