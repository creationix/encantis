// Types are solved as if written, with no order in it (reference 3.3): 250
// small functions, made from a fixed seed, of lets, assignments,
// operators, comparisons with typed parameters, max, abs and if values.
// - The lets, which use only parameters and constants, and the statements
//   after them, in any order, give each variable the same type and the
//   function the same errors, and a variable of no one type is never
//   silent.
// - One that compiles, with the type the checker writes for each variable
//   written in, compiles to the same WAT.

import { describe, expect, test } from 'bun:test'
import type * as AST from './ast'
import { typecheck, typeKey } from './checker'
import { moduleToWat } from './codegen'
import { parse } from './parser'

// mulberry32: the same numbers on every run
function random(seed: number): () => number {
  let s = seed >>> 0
  return () => {
    s = (s + 0x6d2b79f5) >>> 0
    let t = s
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const TYPES = ['u8', 'i8', 'u16', 'i32', 'u32', 'i64', 'u64', 'f32', 'f64']
const PARAMS = ['a', 's', 'b', 'c', 'd', 'e', 'h', 'x', 'y']
const HEAD = `${TYPES.map((t) => `func to_${t}(v: ${t}) -> ${t} => v`).join('\n')}\n`
const SIGNATURE = `${PARAMS.map((p, i) => `${p}: ${TYPES[i]}`).join(', ')}, p: bool`

// One function: its lets, which use no variable, and the statements after
type Program = { lets: string[]; body: string[]; result: string }

function program(next: () => number): Program {
  const pick = <T,>(xs: readonly T[]): T => xs[Math.floor(next() * xs.length)]
  const vars = Array.from({ length: 2 + Math.floor(next() * 3) }, (_, i) => `v${i}`)
  // (one in four has floats: most of the others compile)
  const floats = next() < 0.25
  const params = floats ? PARAMS : PARAMS.slice(0, 7)
  const types = floats ? TYPES : TYPES.slice(0, 7)
  const constant = () => pick(floats ? ['0', '1', '7', '200', '300', '-1', '0.5', '2.0'] : ['0', '1', '7', '200', '300', '-1'])
  const leaf = () => (next() < 0.5 ? pick(vars) : next() < 0.5 ? pick(params) : constant())
  const value = (): string => {
    const v = pick(vars)
    switch (Math.floor(next() * 8)) {
      case 0: return leaf()
      case 1: return `${v} + ${leaf()}`
      case 2: return `${v} * 2`
      case 3: return `${leaf()} - ${v}`
      case 4: return `max(${v}, ${leaf()})`
      case 5: return `abs(${v})`
      case 6: return `if p { ${v} } else { ${leaf()} }`
      default: return `${pick(params)} + ${v}`
    }
  }
  const init = () => (next() < 0.6 ? constant() : next() < 0.5 ? pick(params) : `${pick(params)} + ${constant()}`)
  const lets = [...vars.map((v) => `let ${v} = ${init()}`), 'let hits: u32 = 0']
  const body = Array.from({ length: 2 + Math.floor(next() * 5) }, () => {
    const v = pick(vars)
    switch (Math.floor(next() * 4)) {
      case 0: return `if ${v} < ${pick(params)} { hits += 1 }`
      case 1: return `let _ = to_${pick(types)}(${v})`
      default: return `${v} = ${value()}`
    }
  })
  return { lets, body, result: next() < 0.5 ? `-> ${pick(types)} {\n  return ${pick(vars)}\n}` : `-> u32 {\n  return hits\n}` }
}

const textOf = (p: Program) => `${HEAD}export func f(${SIGNATURE}) ${p.result.replace('{\n', `{\n${[...p.lets, ...p.body].map((s) => `  ${s}\n`).join('')}`)}\n`

function shuffled<T>(xs: readonly T[], next: () => number): T[] {
  const out = [...xs]
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1))
    ;[out[i], out[j]] = [out[j], out[i]]
  }
  return out
}

// The lets of a module with no type written, by name
function untyped(module: AST.Module): AST.LetStmt[] {
  const found: AST.LetStmt[] = []
  const visit = (node: unknown): void => {
    if (!node || typeof node !== 'object') return
    if (Array.isArray(node)) {
      node.forEach(visit)
      return
    }
    const n = node as AST.LetStmt
    if (n.kind === 'LetStmt' && n.type === null && n.pattern.kind === 'IdentPattern' && n.pattern.name !== '_') found.push(n)
    for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value)
  }
  visit(module.decls)
  return found
}

// Each variable's type as the checker writes it, and the errors, with no
// place in them, and of a variable's bounds only the variable and what kind
// they are: an error names the first two, by where they stand, that meet at
// no type
function solved(text: string) {
  const parsed = parse(text)
  if (!parsed.module) throw new Error(parsed.errors.map((e) => e.message).join('\n'))
  const check = typecheck(parsed.module)
  const types = Object.fromEntries(untyped(parsed.module).map((s) => [(s.pattern as AST.IdentPattern).name, check.written(s.pattern.span.start) ?? null]).sort())
  const errors = check.errors.map((e) => e.message.replace(/ at \d+:\d+/g, '').replace(/^('\w+' (?:takes|meets|goes to)) .*/, '$1')).sort()
  return { types, errors, module: parsed.module, check }
}

describe('the order of the statements says nothing of the types (3.3)', () => {
  const next = random(437)
  const programs = Array.from({ length: 250 }, () => program(next))

  test('in any order, the same types and errors', () => {
    const wrong: string[] = []
    for (const p of programs) {
      const text = textOf(p)
      const first = solved(text)
      // (and no variable is left of no type with nothing said)
      const unsaid = (r: ReturnType<typeof solved>) => r.errors.length === 0 && Object.values(r.types).includes(null)
      if (unsaid(first)) wrong.push(`${text}\nno type, and no error`)
      for (let i = 0; i < 2; i++) {
        const other = textOf({ ...p, lets: shuffled(p.lets, next), body: shuffled(p.body, next) })
        const again = solved(other)
        if (unsaid(again)) wrong.push(`${other}\nno type, and no error`)
        if (JSON.stringify([again.types, again.errors]) !== JSON.stringify([first.types, first.errors])) {
          wrong.push(`${text}\n${JSON.stringify(first.types)} ${JSON.stringify(first.errors)}\n---\n${other}\n${JSON.stringify(again.types)} ${JSON.stringify(again.errors)}`)
          break
        }
      }
    }
    expect(wrong.slice(0, 3)).toEqual([])
  }, 60_000)

  test('with the types written in, the same WAT', () => {
    const wrong: string[] = []
    let compiled = 0
    for (const p of programs) {
      const text = textOf(p)
      const { module, check } = solved(text)
      if (check.errors.length > 0) continue
      compiled++
      let written = text
      for (const s of untyped(module).sort((x, y) => y.pattern.span.end - x.pattern.span.end)) {
        written = `${written.slice(0, s.pattern.span.end)}: ${check.written(s.pattern.span.start)}${written.slice(s.pattern.span.end)}`
      }
      const spelled = parse(written).module as AST.Module
      const again = typecheck(spelled)
      if (again.errors.length > 0) {
        wrong.push(`${written}\n${again.errors.map((e) => e.message).join('\n')}`)
        continue
      }
      // (a builtin's scratch local is named by where the call is, which
      // the written types move)
      const wat = (m: AST.Module, c: ReturnType<typeof typecheck>) => moduleToWat(m, c).replace(/(\$__[a-z]+_\d+)_\d+/g, '$1')
      if (wat(spelled, again) !== wat(module, check)) wrong.push(`${written}\nanother WAT`)
    }
    expect(wrong.slice(0, 3)).toEqual([])
    // (enough of them compile to say something)
    expect(compiled).toBeGreaterThan(40)
  }, 60_000)
})
