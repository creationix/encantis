// A mutation fuzzer for the checker: writes cases, with what the TypeScript
// checker says of each, for the Rust checker to be compared with
// (crates/encantis-compiler/examples/checker_fuzz.rs).
//
//   bun crates/tools/checker-fuzz.ts <out.jsonl> [--stage modules|programs|all] [--per N] [--seed N]
//       [--extra <dir>] [--no-dump] [--full-dump] [--no-mutants] [--splice] [--many] [--only <part of a name>]
//
// The corpus of `modules` is every source that parses as a module: the spec
// blocks (those with expected errors too) and their twins, the .ents files of
// examples/, lib/ and the fixtures (and of --extra <dir>, another checkout),
// each as one module, and the sources written in the compiler's unit tests
// (every string or template literal of the *.test.ts files that parses as a
// module and declares something). Each is a case as it is, and `--per N`
// (default 12) mutants of it that still parse: an identifier swapped for
// another of the file, a type name for another, a line deleted, duplicated
// or moved, a literal changed, an operator swapped, `mut` added or removed,
// a declaration renamed to clash with another, an expression cast, an
// argument added or removed, and so on, one to three at a time, the same
// ones each run (--seed).
//
// A module case is checked with `typecheck(module, { source })`; where it
// has no errors, or is small, the result's tables are written too (`dump`):
// a hash of each, or with --full-dump its lines, to see what differs in the
// cases `--only` names (a source's mutants are the same ones each run).
// The corpus of `programs` is every .ents file that imports source files,
// with the files it loads, and the programs the unit tests write (see
// testPrograms): a case mutates one of the files, and is checked with
// `typecheckProgram`, without and with tests.
import { readdirSync, readFileSync, writeFileSync, appendFileSync, statSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'
import { parse } from '../../packages/compiler/parser'
import { typecheck, typecheckProgram, type TypeCheckResult } from '../../packages/compiler/checker'
import { typeToString } from '../../packages/compiler/types'
import { isSourceImport, loadModule, resolveModulePath } from '../../packages/compiler/loader'
import type * as AST from '../../packages/compiler/ast'

const repo = resolve(import.meta.dir, '../..')
const args = process.argv.slice(2)
const flag = (name: string) => args.includes(name)
const value = (name: string) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined)
const outPath = args.find((a, i) => !a.startsWith('--') && !(i > 0 && ['--stage', '--per', '--seed', '--extra', '--only'].includes(args[i - 1])))
if (!outPath) throw new Error('usage: bun crates/tools/checker-fuzz.ts <out.jsonl> [--stage modules|programs|all] [--per N] [--seed N] [--extra dir]')
const stage = value('--stage') ?? 'all'
const per = Number(value('--per') ?? 12)
const seed = Number(value('--seed') ?? 1)
const extra = value('--extra') ? resolve(value('--extra') as string) : null
const only = value('--only')
const withDump = !flag('--no-dump')
const withMutants = !flag('--no-mutants')
const fullDump = flag('--full-dump')
// --splice: a mutation may also take a declaration or a statement of another
// source. --many: three to seven mutations at a time, not one to three.
const splice = flag('--splice')
const many = flag('--many')

// === Random numbers, the same ones each run ===

function rng(seed: number) {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
function hash(text: string): number {
  let h = 2166136261
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619)
  return h >>> 0
}

// === The corpus ===

type Source = { name: string; content: string }

// As readSpec of spec/spec.test.ts
function specBlocks(md: string, regionsOnly: boolean): { lang: string; meta: string; content: string; line: number }[] {
  const blocks: { lang: string; meta: string; content: string; line: number }[] = []
  let offset = 0
  let open: { lang: string; meta: string; start: number; line: number } | null = null
  let region = false
  md.split('\n').forEach((line, i) => {
    const lineEnd = offset + line.length + 1
    const fence = /^```(\S*)\s*(.*)$/.exec(line)
    if (open) {
      if (line.startsWith('```')) {
        if (region || !regionsOnly) blocks.push({ lang: open.lang, meta: open.meta, line: open.line, content: md.slice(open.start, Math.max(open.start, offset - 1)) })
        open = null
      }
    } else if (fence) {
      open = { lang: fence[1], meta: fence[2].trim(), start: lineEnd, line: i + 1 }
    } else {
      const marker = /^<!--\s*spec:(begin|end)\s*(compile)?\s*-->$/.exec(line.trim())
      if (marker?.[1] === 'begin') region = true
      else if (marker && !marker[2]) region = false
    }
    offset = lineEnd
  })
  return blocks
}

function entsFiles(dir: string): string[] {
  const found: string[] = []
  for (const entry of readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (entry.name.endsWith('.ents')) found.push(join(entry.parentPath, entry.name))
  }
  return found.sort()
}

const parses = (content: string): AST.Module | null => {
  try {
    const parsed = parse(content)
    return parsed.errors.length === 0 && parsed.module ? parsed.module : null
  } catch {
    return null
  }
}

const LITERAL = '`(?:[^`\\\\]|\\\\[\\s\\S])*`|\'(?:[^\'\\\\\\n]|\\\\.)*\'|"(?:[^"\\\\\\n]|\\\\.)*"'

// The constants of a TypeScript file that are a string (`const MAX = ...`),
// by name, each with where it is written: a template that names one
// (`export ${MAX}`) is read with it
type Consts = { name: string; at: number; text: string }[]
function constsOf(ts: string): Consts {
  const consts: Consts = []
  const re = new RegExp(`\\bconst\\s+([A-Za-z_]\\w*)\\s*(?::\\s*string\\s*)?=\\s*(${LITERAL})`, 'g')
  for (let m = re.exec(ts); m; m = re.exec(ts)) {
    const text = textOf(m[2], consts, m.index)
    if (text !== null) consts.push({ name: m[1], at: m.index, text })
  }
  return consts
}

// A literal's text. The parts of a template are worked out from the
// constants written before it; one that cannot be is read as a name.
function textOf(literal: string, consts: Consts, at: number): string | null {
  const known = new Map<string, string>()
  for (const c of consts) if (c.at < at) known.set(c.name, c.text)
  for (const body of [literal, literal.replace(/\$\{[^{}]*\}/g, 'x')]) {
    try {
      const made = new Function(...known.keys(), `return ${body}`)(...known.values())
      if (typeof made === 'string') return made
    } catch {
      // a part that is no constant, or not a literal after all
    }
  }
  return null
}

// The strings and template literals of a TypeScript file, as their text:
// a rough reading, which keeps whatever parses as a module
function literalsOf(ts: string): string[] {
  const found: string[] = []
  const consts = constsOf(ts)
  const re = new RegExp(LITERAL, 'g')
  for (let m = re.exec(ts); m; m = re.exec(ts)) {
    if (m[0].length < 10 || !/\b(func|def|type|global|data|import|export|memory|enum|test)\b/.test(m[0])) continue
    const text = textOf(m[0], consts, m.index)
    if (text !== null) found.push(text)
  }
  return found
}

// The programs the unit tests write: within one test, every 'name.ents'
// that is followed by a literal or by the name of a string constant
// (`writeFile(join(dir, 'lib.ents'), '...')`, `'main.ents': source`,
// `['/p/lib.ents', '...']`) is a file of the program, and each file that
// imports another is an entry. A file written twice gives two programs.
type Program = { name: string; files: Record<string, string>; entry: string }
function testPrograms(): Program[] {
  const programs: Program[] = []
  const seen = new Set<string>()
  for (const file of readdirSync(join(repo, 'packages/compiler')).filter((f) => f.endsWith('.test.ts')).sort()) {
    const ts = readFileSync(join(repo, 'packages/compiler', file), 'utf8')
    const consts = constsOf(ts)
    const tests = [...ts.matchAll(/\n\s*(?:test|it)(?:\.\w+)?\(/g)].map((m) => m.index as number)
    const re = new RegExp(`'(?:/\\w+/)?([\\w-]+\\.ents)'\\s*\\)?\\s*[,:]\\s*(${LITERAL}|[A-Za-z_]\\w*)`, 'g')
    let files: Record<string, string> = {}
    let test = -1
    let n = 0
    for (let m = re.exec(ts); m; m = re.exec(ts)) {
      const at = tests.findLastIndex((start) => start <= m.index)
      if (at !== test) files = {}
      test = at
      const text = /^[`'"]/.test(m[2]) ? textOf(m[2], consts, m.index) : (consts.findLast((c) => c.name === m[2] && c.at < m.index)?.text ?? null)
      if (text === null || parses(text) === null) continue
      files = { ...files, [`/t/${m[1]}`]: text }
      if (Object.keys(files).length < 2) continue
      for (const [entry, content] of Object.entries(files)) {
        if (!/import\s+"\.\.?\//.test(content)) continue
        const key = JSON.stringify([files, entry])
        if (seen.has(key)) continue
        seen.add(key)
        programs.push({ name: `${file}#${++n}:${entry.slice(3)}`, files, entry })
      }
    }
  }
  return programs
}

function moduleSources(): Source[] {
  const sources: Source[] = []
  const specs = [
    ...readdirSync(join(repo, 'spec')).filter((f) => f.endsWith('.md') && f !== 'README.md').sort().map((f) => ({ name: `spec/${f}`, regionsOnly: false })),
    { name: 'docs/encantis.md', regionsOnly: true },
  ]
  for (const { name, regionsOnly } of specs) {
    const md = readFileSync(join(repo, name), 'utf8').replace(/\r\n/g, '\n')
    for (const block of specBlocks(md, regionsOnly)) {
      if (block.lang === 'ents' && (block.meta === '' || block.meta === 'Module' || block.meta === 'same-wasm')) sources.push({ name: `${name}:${block.line}`, content: block.content })
    }
  }
  for (const dir of ['examples', 'lib', 'packages/compiler/tests/fixtures']) {
    for (const file of entsFiles(join(repo, dir))) sources.push({ name: relative(repo, file).split(sep).join('/'), content: readFileSync(file, 'utf8') })
  }
  if (extra) for (const file of entsFiles(extra)) sources.push({ name: `extra/${relative(extra, file).split(sep).join('/')}`, content: readFileSync(file, 'utf8') })
  for (const file of readdirSync(join(repo, 'packages/compiler')).filter((f) => f.endsWith('.test.ts')).sort()) {
    const seen = new Set<string>()
    let n = 0
    for (const content of literalsOf(readFileSync(join(repo, 'packages/compiler', file), 'utf8'))) {
      if (seen.has(content)) continue
      seen.add(content)
      sources.push({ name: `${file}#${++n}`, content })
    }
  }
  const seen = new Set<string>()
  return sources.filter((s) => {
    if (seen.has(s.content) || (only && !s.name.includes(only))) return false
    seen.add(s.content)
    return parses(s.content) !== null
  })
}

// === Mutations ===

const KEYWORDS = new Set(
  'if elif else while for in loop match break continue return when defer func let set global data def type enum import export memory inline mut as true false int float sizeof comptime test assert host and or not'.split(' '),
)
const PRIMITIVES = 'i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool i128 u128 u256 int float'.split(' ')
const BINARY = ['+', '-', '*', '/', '%', '&', '|', '^', '<<', '>>', '<<<', '>>>', '==', '!=', '<', '>', '<=', '>=', '&&', '||', '+%', '-%', '*%', '??']
const ASSIGN = ['=', '+=', '-=', '*=', '/=', '%=', '&=', '|=', '^=', '<<=', '>>=']
const LITERALS = ['0', '1', '2', '255', '256', '65536', '4294967296', '18446744073709551615', '340282366920938463463374607431768211456', '1.5', '0.0', '-1', '0x7f', "'a'", '"ab"', 'true', 'false', '1:u8', '3:i64', '2.5:f32', '(1, 2)', '[1, 2, 3]', '(x: 1, y: 2)']
const TYPES = ['*u8', '[]u8', '[*]u8', '*mut u8', '[]mut i32', '[4]u8', '(i32, i32)', '(x: i32, y: f64)', '?*u8', '[2x2]i32', '() -> i32', '(i32) -> i32']

type Token = { text: string; start: number; kind: 'ident' | 'type' | 'keyword' | 'number' | 'string' | 'op' | 'space' | 'comment' | 'punct' }

function tokenize(source: string): Token[] {
  const tokens: Token[] = []
  const re = /\/\/[^\n]*|"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`(?:[^`\\]|\\[\s\S])*`|[A-Za-z_][A-Za-z0-9_-]*|\d[A-Za-z0-9_.]*|\s+|[-+*/%&|^<>=!?]+|[\s\S]/gy
  for (let m = re.exec(source); m; m = re.exec(source)) {
    const text = m[0]
    const c = text[0]
    const kind: Token['kind'] =
      text.startsWith('//') ? 'comment'
      : c === '"' || c === "'" || c === '`' ? 'string'
      : /[A-Za-z_]/.test(c) ? (KEYWORDS.has(text) ? 'keyword' : PRIMITIVES.includes(text) || /^[A-Z]/.test(text) || /^[iuf]\d+$/.test(text) ? 'type' : 'ident')
      : /\d/.test(c) ? 'number'
      : /\s/.test(c) ? 'space'
      : /[-+*/%&|^<>=!?]/.test(c) ? 'op'
      : 'punct'
    tokens.push({ text, start: m.index, kind })
  }
  return tokens
}

// What other sources of the corpus declare, and the statements they have:
// a mutant may take one, which puts together what no one source does
const donors: { decls: string[]; statements: string[] } = { decls: [], statements: [] }
function give(source: string) {
  const lines = source.split('\n')
  for (let i = 0; i < lines.length; i++) {
    if (/^(export\s+("\w*"\s+)?)?(inline\s+)?(func|def|global|type|data|enum|test)\b/.test(lines[i])) {
      let j = i + 1
      while (j < lines.length && (/^\s/.test(lines[j]) || /^[})\]]/.test(lines[j]))) j++
      const decl = lines.slice(i, j).join('\n')
      if (decl.length < 600) donors.decls.push(decl)
    } else if (/^\s+\S/.test(lines[i]) && !/[{}]/.test(lines[i]) && lines[i].length < 120) donors.statements.push(lines[i].trim())
  }
}

// The modules a mutant may import in place of the one it does: the files of
// the program being mutated, as an import names them
let modulePaths: string[] = []

// One mutation of a source, or null where this one has no place in it
function mutateOnce(source: string, random: () => number): string | null {
  const tokens = tokenize(source)
  const pick = <T>(items: readonly T[]): T => items[Math.floor(random() * items.length)]
  const of = (kind: Token['kind']) => tokens.filter((t) => t.kind === kind)
  const replace = (t: Token, text: string) => source.slice(0, t.start) + text + source.slice(t.start + t.text.length)
  const insert = (at: number, text: string) => source.slice(0, at) + text + source.slice(at)
  const idents = of('ident')
  const types = of('type')
  const lines = source.split('\n')
  const lineOp = (make: (i: number) => string[] | null): string | null => {
    if (lines.length < 2) return null
    const made = make(Math.floor(random() * lines.length))
    return made ? made.join('\n') : null
  }
  const declared = tokens.flatMap((t, i) => {
    if (t.kind !== 'keyword' || !['func', 'def', 'type', 'global', 'data', 'let', 'enum', 'for'].includes(t.text)) return []
    const next = tokens.slice(i + 1).find((n) => n.kind !== 'space')
    return next && (next.kind === 'ident' || next.kind === 'type') ? [next] : []
  })
  const ops: (() => string | null)[] = [
    // an identifier for another of the file
    () => (idents.length > 1 ? replace(pick(idents), pick(idents).text) : null),
    () => (idents.length > 1 ? replace(pick(idents), pick(idents).text) : null),
    () => (idents.length > 1 ? replace(pick(idents), pick(idents).text) : null),
    // a type name for another in scope, or a type of another shape
    () => (types.length > 0 ? replace(pick(types), random() < 0.7 ? pick([...types.map((t) => t.text), ...PRIMITIVES]) : pick(TYPES)) : null),
    () => (types.length > 0 ? replace(pick(types), pick([...types.map((t) => t.text), ...PRIMITIVES])) : null),
    // an identifier where a type is, and a type where an identifier is
    () => (types.length > 0 && idents.length > 0 ? (random() < 0.5 ? replace(pick(types), pick(idents).text) : replace(pick(idents), pick(types).text)) : null),
    // a line deleted, duplicated, moved
    () => lineOp((i) => [...lines.slice(0, i), ...lines.slice(i + 1)]),
    () => lineOp((i) => [...lines.slice(0, i + 1), lines[i], ...lines.slice(i + 1)]),
    () => lineOp((i) => (i + 1 < lines.length ? [...lines.slice(0, i), lines[i + 1], lines[i], ...lines.slice(i + 2)] : null)),
    () => lineOp((i) => {
      const j = Math.floor(random() * lines.length)
      const rest = [...lines.slice(0, i), ...lines.slice(i + 1)]
      return [...rest.slice(0, j), lines[i], ...rest.slice(j)]
    }),
    // a literal changed
    () => {
      const literals = [...of('number'), ...of('string'), ...tokens.filter((t) => t.text === 'true' || t.text === 'false')]
      return literals.length > 0 ? replace(pick(literals), pick(LITERALS)) : null
    },
    () => {
      const numbers = of('number')
      if (numbers.length === 0) return null
      const t = pick(numbers)
      return replace(t, pick([`${t.text}0`, `${t.text}:u8`, `${t.text}:i64`, `${t.text}.5`, `-${t.text}`, `${t.text}:f32`, `0x${t.text}`]))
    },
    // an identifier for a literal, and a literal for an identifier
    () => (idents.length > 0 ? (random() < 0.5 ? replace(pick(idents), pick(LITERALS)) : (of('number').length > 0 ? replace(pick(of('number')), pick(idents).text) : null)) : null),
    // an operator swapped
    () => {
      const found = tokens.filter((t) => t.kind === 'op' && BINARY.includes(t.text))
      return found.length > 0 ? replace(pick(found), pick(BINARY)) : null
    },
    () => {
      const found = tokens.filter((t) => t.kind === 'op' && ASSIGN.includes(t.text))
      return found.length > 0 ? replace(pick(found), pick(ASSIGN)) : null
    },
    // a prefix put before a name, or taken off
    () => (idents.length > 0 ? insert(pick(idents).start, pick(['-', '!', '~', '&', '*', '&mut ', '?'])) : null),
    () => {
      const found = tokens.filter((t) => ['-', '!', '~', '&', '*', '?'].includes(t.text))
      return found.length > 0 ? replace(pick(found), '') : null
    },
    // mut added or removed
    () => {
      const found = tokens.filter((t) => t.text === 'mut')
      return found.length > 0 ? replace(pick(found), '') : null
    },
    () => {
      const found = tokens.filter((t) => ['*', ']', '=', '&'].includes(t.text))
      if (found.length === 0) return null
      const t = pick(found)
      return insert(t.start + t.text.length, t.text === '=' ? ' mut ' : 'mut ')
    },
    // a keyword for one like it
    () => {
      const groups = [['let', 'def', 'global', 'data', 'set'], ['while', 'if', 'loop'], ['break', 'continue', 'return'], ['func', 'inline func', 'export func'], ['def', 'type'], ['and', 'or']]
      const found = tokens.filter((t) => t.kind === 'keyword' && groups.some((g) => g.includes(t.text)))
      if (found.length === 0) return null
      const t = pick(found)
      return replace(t, pick(pick(groups.filter((g) => g.includes(t.text)))))
    },
    () => {
      const found = tokens.filter((t) => ['export', 'inline', 'comptime', 'defer', 'return'].includes(t.text))
      if (found.length > 0 && random() < 0.5) return replace(pick(found), '')
      const starts = tokens.filter((t) => ['func', 'global', 'type', 'def', 'data', 'memory', 'enum'].includes(t.text))
      if (starts.length > 0 && random() < 0.5) return insert(pick(starts).start, pick(['export ', 'inline ', 'export "x" ']))
      return idents.length > 0 ? insert(pick(idents).start, pick(['comptime ', 'defer ', 'return ', 'mut ', 'let ', 'set '])) : null
    },
    // a declaration renamed to clash with another, where it is declared only or everywhere
    () => {
      if (declared.length < 2) return null
      const [a, b] = [pick(declared), pick(declared)]
      if (a.text === b.text) return null
      return random() < 0.5 ? replace(a, b.text) : source.replace(new RegExp(`\\b${a.text}\\b(?![-\\w])`, 'g'), b.text)
    },
    // a parameter or a field renamed as another name of the file
    () => {
      const found = tokens.filter((t, i) => t.kind === 'ident' && tokens[i + 1]?.text === ':')
      return found.length > 0 && idents.length > 0 ? replace(pick(found), pick([...idents, ...declared]).text) : null
    },
    // an expression cast or annotated
    () => {
      const found = tokens.filter((t) => t.kind === 'ident' || t.kind === 'number' || t.text === ')' || t.text === ']')
      if (found.length === 0) return null
      const t = pick(found)
      const type = pick([...PRIMITIVES, ...types.map((x) => x.text), ...TYPES])
      return insert(t.start + t.text.length, random() < 0.75 ? ` as ${type}` : `:${type}`)
    },
    // an argument or an element more or less
    () => {
      const found = tokens.filter((t) => t.text === ')' || t.text === ']')
      if (found.length === 0) return null
      return insert(pick(found).start, pick([', 0', ', 1', `, ${idents.length > 0 ? pick(idents).text : 'x'}`, ',']))
    },
    () => {
      const commas = tokens.map((t, i) => (t.text === ',' ? i : -1)).filter((i) => i >= 0)
      if (commas.length === 0) return null
      const i = pick(commas)
      let j = i + 1
      let depth = 0
      for (; j < tokens.length; j++) {
        const x = tokens[j].text
        if ('([{'.includes(x)) depth++
        else if (')]}'.includes(x)) {
          if (depth === 0) break
          depth--
        } else if (x === ',' && depth === 0) break
        else if (x.includes('\n') && depth === 0) break
      }
      return j < tokens.length ? source.slice(0, tokens[i].start) + source.slice(tokens[j].start) : null
    },
    () => {
      const found = tokens.filter((t, i) => t.text === '(' && (tokens[i - 1]?.kind === 'ident' || tokens[i - 1]?.kind === 'type'))
      if (found.length === 0) return null
      const t = pick(found)
      return insert(t.start + 1, pick(['0, ', 'x: 1, ', `${idents.length > 0 ? pick(idents).text : 'x'}, `, 'u8, ', 'comptime T: type, ']))
    },
    // a token gone, or twice, or two changed round
    () => {
      const found = tokens.filter((t) => t.kind !== 'space' && t.kind !== 'comment')
      return found.length > 0 ? replace(pick(found), '') : null
    },
    () => {
      const found = tokens.filter((t) => t.kind === 'ident' || t.kind === 'number' || t.kind === 'type')
      if (found.length < 2) return null
      const [a, b] = [pick(found), pick(found)]
      if (a.start >= b.start) return null
      return source.slice(0, a.start) + b.text + source.slice(a.start + a.text.length, b.start) + a.text + source.slice(b.start + b.text.length)
    },
    // a member or an index put after a name, or another member asked of it
    () => (idents.length > 0 ? ((t) => insert(t.start + t.text.length, pick(['.len', '.ptr', '.*', '[0]', '[1..]', '.x', '.0', `.${pick(idents).text}`, '()', '(0)', '.len()', ' ?? 0'])))(pick(idents)) : null),
    () => {
      const found = tokens.filter((t, i) => t.kind === 'ident' && tokens[i - 1]?.text === '.')
      return found.length > 0 ? replace(pick(found), pick(['len', 'ptr', 'x', 'y', 'wid', 'cap', ...idents.map((t) => t.text)])) : null
    },
    // a bracket of another kind, a pointer of another kind
    () => {
      const found = tokens.filter((t) => t.text === '*' || t.text === '?')
      return found.length > 0 ? replace(pick(found), pick(['[]', '[*]', '?*', '*mut ', '[3]', '?', '*'])) : null
    },
    // a block of statements wrapped, or a statement put in a block
    () => lineOp((i) => (lines[i].trim() && !/[{}]/.test(lines[i]) && /^\s+/.test(lines[i]) ? [...lines.slice(0, i), pick([`if true { ${lines[i].trim()} }`, `while false { ${lines[i].trim()} }`, `loop { ${lines[i].trim()} }`, `defer ${lines[i].trim()}`, `for i in 3 { ${lines[i].trim()} }`]), ...lines.slice(i + 1)] : null)),
    // a declaration copied to the end under another name, or put in a test
    () => lineOp((i) => (/^(export\s+)?(inline\s+)?(func|def|global|type|data|enum)\b/.test(lines[i]) && !/[{(]\s*$/.test(lines[i]) ? [...lines, pick([lines[i], `test "t" {\n${lines[i].replace(/^export\s+("\w*"\s+)?/, '')}\n}`])] : null)),
  ]
  // Characters that are two UTF-16 code units, or more than one byte, before
  // what is reported: in a comment, in a string, in a name
  ops.push(
    () => lineOp((i) => [...lines.slice(0, i), pick(['// \u{1F600} \u00e9', '// \u00e9\u03a9', '  // \u{1D4B3}\u{1F600}\u{1F600}']), ...lines.slice(i)]),
    () => (of('string').length > 0 ? replace(pick(of('string')), pick(['"\u{1F600}"', '"\u00e9a"', "'\u00e9'", '"a\u{1D4B3}b"'])) : null),
    () => {
      if (idents.length === 0) return null
      const name = pick(idents).text
      return source.replace(new RegExp(`(?<![-\\w.])${name}(?![-\\w])`, 'g'), name + pick(['\u00e9', '\u03a9x', '\u{1D4B3}', '-\u00e9-1']))
    },
    () => {
      const numbers = of('number')
      return numbers.length > 0 ? replace(pick(numbers), pick(['9007199254740993', '4294967295', '2147483648', '-2147483649', '1.0e400', '16777217.0', '0.1', '1e3', '0b101', '0o17', '0x1_0', '1_000', '0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF', '-9223372036854775809', '3.4028235677973366e38', '1.0e-400', '5e-324', '0.30000000000000004', '123456789012345678901234567890.0'])) : null
    },
  )
  // a string for another of the file (the name of an import or an export,
  // the path of a module), and an import of a file for one of another
  ops.push(
    () => (of('string').length > 1 ? replace(pick(of('string')), pick(of('string')).text) : null),
    () => {
      const found = tokens.filter((t, i) => t.kind === 'string' && tokens.slice(Math.max(0, i - 2), i).some((b) => b.text === 'import'))
      return found.length > 0 && modulePaths.length > 0 ? replace(pick(found), `"${pick(modulePaths)}"`) : null
    },
  )
  if (splice && donors.decls.length > 0) {
    // a declaration of another source at the end or at the start, and a statement of another source in a body
    ops.push(() => `${source}\n${pick(donors.decls)}\n`)
    ops.push(() => `${source}\n${pick(donors.decls)}\n`)
    ops.push(() => `${pick(donors.decls)}\n${source}`)
    const statement = () => lineOp((i) => (/^\s+\S/.test(lines[i]) ? [...lines.slice(0, i), lines[i].replace(/\S.*$/, '') + pick(donors.statements), ...lines.slice(i)] : null))
    ops.push(statement, statement)
  }
  for (let tries = 0; tries < 8; tries++) {
    const made = pick(ops)()
    if (made !== null && made !== source) return made
  }
  return null
}

function mutants(source: Source, count: number): Source[] {
  const random = rng(hash(source.name) ^ seed)
  const found: Source[] = []
  const seen = new Set([source.content])
  for (let tries = 0; found.length < count && tries < count * 6; tries++) {
    let content: string | null = source.content
    const steps = many ? 3 + Math.floor(random() * 5) : random() < 0.6 ? 1 : random() < 0.7 ? 2 : 3
    for (let i = 0; i < steps && content !== null; i++) content = mutateOnce(content, random)
    if (content === null || seen.has(content)) continue
    seen.add(content)
    found.push({ name: `${source.name}~${tries}`, content })
  }
  return found
}

// === What TypeScript says ===

const errorsOf = (errors: { offset: number; message: string; notes?: unknown }[]) => errors.map((e) => ({ offset: e.offset, message: e.message, notes: e.notes }))
const pad = (n: number) => String(n).padStart(8, '0')

// Some of a result's tables, as lists of lines (dump_of of checker_fuzz.rs)
function dumpOf(module: AST.Module, r: TypeCheckResult): Record<string, unknown> {
  const sorted = (lines: string[]) => [...new Set(lines)].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))
  const d: Record<string, unknown> = {}
  d.partial = r.partial
  d.warnings = errorsOf(r.warnings)
  d.types = [...r.types].map(([k, t]) => `${k} -> ${typeToString(t)}`)
  d.symbols = [...r.symbols].map(([name, sym]) => {
    const type = sym.kind === 'generic' || sym.kind === 'typefunc' ? '' : typeToString(sym.type)
    const more =
      sym.kind === 'type' && sym.unique ? ' unique'
      : sym.kind === 'func' ? `${sym.inline ? ' inline' : ''}${sym.host ? ' host' : ''}${sym.alias !== undefined ? ` alias=${sym.alias}` : ''}`
      : sym.kind === 'global' && sym.fromHost ? ' fromHost'
      : sym.kind === 'variant' ? ` #${sym.index}`
      : ''
    return `${name}: ${sym.kind} ${type}${more}`
  })
  d.references = sorted([...r.references].map(([k, v]) => `${pad(k)} -> [${v.join(', ')}]`))
  d.symbolRefs = sorted([...r.symbolRefs].map(([k, v]) => `${pad(k)} -> ${v}`))
  d.symbolDefOffsets = [...r.symbolDefOffsets].map(([k, v]) => `${k} -> ${v}`)
  d.fieldNames = sorted([...r.fieldNames].map(([k, v]) => `${pad(k)} -> ${v.map((f) => `${f.file ?? 'null'}@${f.offset}`).join(',')}`))
  d.funcNames = [...r.funcNames].map(([decl, name]) => `${decl.span.start} -> ${name}`)
  const valueText = (v: { kind: string; value?: unknown; f32?: number; id?: number; type?: never; name?: string }) =>
    v.kind === 'float' ? `float ${Object.is(v.value, -0) ? '-0' : String(v.value)}${v.f32 !== undefined ? ` f32=${String(v.f32)}` : ''}`
    : v.kind === 'data_ptr' ? `data_ptr ${v.id}`
    : v.kind === 'type' ? `type ${typeToString(v.type as never)}`
    : v.kind === 'func' ? `func ${v.name}`
    : `${v.kind} ${String(v.value)}`
  d.instances = r.instances.map((i) => `${i.name} | ${i.label} | ${i.args.map(valueText).join(', ')} | ${i.askedBy.module} ${i.askedBy.program} [${[...i.askedBy.tests].join(', ')}] | ${i.requests.map((q) => q.name).join(', ')}`)
  d.externs = [...r.externs].map(([k, e]) => `${k} -> ${e.module} ${e.name} ${e.label ?? ''}`)
  d.literals = r.literals.map((l) => `${l.id} ${l.expr.kind} ${l.expr.span.start}`)
  d.applications = [...r.applications].map(([decl, apps]) => `${decl.span.start} -> ${apps.map((a) => `${a.shown} = ${typeToString(a.type)} (${a.args.map((t) => typeToString(t)).join(', ')})`).join('; ')}`)
  d.funcSyms = [...r.funcSyms].map(([decl, sym]) => `${decl.span.start} -> ${sym.kind} ${sym.kind === 'generic' || sym.kind === 'typefunc' ? '' : typeToString(sym.type)}`)
  d.refusedOwn = [...r.refusedOwn].map(([decl, sym]) => `${decl.span.start} -> ${sym.kind} ${sym.kind === 'generic' || sym.kind === 'typefunc' ? '' : typeToString(sym.type)}`)
  d.calledFromInstances = [...r.calledFromInstances].map(([k, calls]) => `${k} -> ${calls.map((c) => `${c.path}@${c.offset} ${c.label}`).join('; ')}`)
  d.instanceHidden = [...r.instanceHidden.keys()]
  d.takenOver = sorted([...r.takenOver].map(([k, sym]) => `${pad(k)} -> ${sym.kind} ${sym.kind === 'generic' || sym.kind === 'typefunc' ? '' : typeToString(sym.type)}`))
  d.varFrames = sorted([...r.varFrames].map(([k, v]) => `${pad(k)} -> ${v}`))
  d.patternEnums = sorted([...r.patternEnums].map(([k, t]) => `${pad(k)} -> ${typeToString(t)}`))
  d.unseen = sorted([...r.unseen].map((k) => pad(k)))

  // The tables keyed by node, by where the node is and its kind
  const nodes: { kind: string; span: { start: number; end: number } }[] = []
  const seen = new Set<object>()
  const walk = (node: unknown) => {
    if (typeof node !== 'object' || node === null || seen.has(node)) return
    seen.add(node)
    if (Array.isArray(node)) return node.forEach(walk)
    const n = node as { kind?: unknown; span?: { start: number; end: number } }
    if (typeof n.kind === 'string' && n.span && typeof n.span.start === 'number') nodes.push(n as (typeof nodes)[number])
    // a bound type holds a resolved type, which is no node
    for (const [key, child] of Object.entries(node)) if (!(n.kind === 'BoundType' && key === 'type') && key !== 'span') walk(child)
  }
  walk(module.decls)
  for (const inst of r.instances) walk(inst.decl)
  const byNode = (name: string, of: (node: never) => string | undefined) => {
    d[name] = sorted(nodes.flatMap((n) => {
      const s = of(n as never)
      return s === undefined ? [] : [`${pad(n.span.start)}:${n.span.end}:${n.kind}${s}`]
    }))
  }
  const typed = (table: Map<AST.Expr, unknown>) => (n: AST.Expr) => (table.has(n) ? ` -> ${typeToString(table.get(n) as never)}` : undefined)
  const has = (table: { has(n: never): boolean }) => (n: never) => (table.has(n) ? '' : undefined)
  byNode('exprTypes', typed(r.exprTypes))
  byNode('coercions', typed(r.coercions))
  byNode('calls', (n: AST.CallExpr) => {
    const c = r.calls.get(n)
    return c === undefined ? undefined : c.kind === 'CallExpr' ? ` -> call ${c.callee.kind} ${c.args.length}` : ` -> tuple ${c.elements.length}`
  })
  byNode('fieldOrder', (n: AST.TupleExpr) => (r.fieldOrder.has(n) ? ` -> [${(r.fieldOrder.get(n) as number[]).join(', ')}]` : undefined))
  byNode('unproven', has(r.unproven))
  byNode('addressed', has(r.addressed))
  byNode('fills', has(r.fills))
  byNode('variants', (n: AST.Expr) => (r.variants.has(n) ? ` -> ${r.variants.get(n)}` : undefined))
  byNode('payloads', (n: AST.CallExpr) => (r.payloads.has(n) ? ` -> ${(r.payloads.get(n) as AST.TupleExpr).elements.length}` : undefined))
  byNode('constants', (n: AST.Expr) => (r.constants.has(n) ? ` -> ${valueText(r.constants.get(n) as never)}` : undefined))
  byNode('leftOut', has(r.leftOut as never))
  byNode('nested', has(r.nested))
  byNode('nestedCalls', has(r.nestedCalls))
  // A table is written as a hash of its lines and their number, unless
  // --full-dump asks for the lines: the cases of a run are many
  if (!fullDump) for (const [k, v] of Object.entries(d)) if (Array.isArray(v) && k !== 'warnings') d[k] = `h:${hash((v as string[]).join('\n')).toString(16)}:${v.length}`
  return d
}

function checkModule(content: string): { ts: unknown; ms: number } {
  const module = parses(content)
  if (!module) return { ts: { parse: 'error' }, ms: 0 }
  const started = performance.now()
  let ts: Record<string, unknown>
  try {
    const result = typecheck(module, { source: content })
    ts = { errors: errorsOf(result.errors) }
    // The tables are the editor's also where there are errors: of a small source, those too
    if (withDump && (result.errors.length === 0 || content.length < 3000)) ts.dump = dumpOf(module, result)
    // The same tree checked again: what the first check left on it is there
    ts.again = errorsOf(typecheck(module, { source: content }).errors)
    // As `encantis compile` checks it: without its tests, and without its text
    const again = parses(content) as AST.Module
    ts.plain = errorsOf(typecheck(again, { includeTests: false }).errors)
    // With the other defaults for a number no type is written for
    const wide = typecheck(parses(content) as AST.Module, { source: content, defaultInt: 'i64', defaultFloat: 'f32' })
    ts.wide = { errors: errorsOf(wide.errors), types: [...wide.types].map(([k, t]) => `${k} -> ${typeToString(t)}`) }
  } catch (e) {
    ts = { threw: String(e).slice(0, 300) }
  }
  return { ts: JSON.parse(JSON.stringify(ts)), ms: performance.now() - started }
}

async function checkProgram(files: Record<string, string>, entry: string): Promise<{ ts: unknown; ms: number }> {
  const started = performance.now()
  const ts: Record<string, unknown> = {}
  const size = Object.values(files).reduce((n, c) => n + c.length, 0)
  for (const includeTests of [false, true]) {
    const p: Record<string, unknown> = {}
    ts[includeTests ? 'tests' : 'plain'] = p
    try {
      const load = await loadModule(entry, { includeTests, readFile: async (path) => files[path] ?? null })
      p.loadErrors = load.errors.map((e) => e.message)
      if (load.errors.length > 0) continue
      const check = typecheckProgram(load.modules, entry, { includeTests })
      p.errors = errorsOf(check.errors)
      // The tables of each module of a program that checks, unless it is a large one
      if (withDump && check.errors.length === 0 && size < 40000) {
        p.dump = Object.fromEntries([...check.results].map(([path, result]) => [path, dumpOf((load.modules.get(path) as { module: AST.Module }).module, result)]))
      }
    } catch (e) {
      p.threw = String(e).slice(0, 300)
    }
  }
  return { ts: JSON.parse(JSON.stringify(ts)), ms: performance.now() - started }
}

// === The cases ===

writeFileSync(outPath, '')
let written = 0
let buffer: string[] = []
const write = (line: unknown) => {
  buffer.push(JSON.stringify(line))
  written++
  if (buffer.length >= 200) flush()
}
const flush = () => {
  if (buffer.length > 0) appendFileSync(outPath, buffer.join('\n') + '\n')
  buffer = []
}

if (stage === 'modules' || stage === 'all') {
  const sources = moduleSources()
  for (const source of sources) give(source.content)
  let threw = 0
  for (const source of sources) {
    // a large source costs as much to check as many small ones
    const count = !withMutants ? 0 : source.content.length > 60000 ? Math.ceil(per / 6) : source.content.length > 15000 ? Math.ceil(per / 3) : per
    for (const s of [source, ...mutants(source, count * 3).filter((m) => parses(m.content) !== null).slice(0, count)]) {
      const { ts, ms } = checkModule(s.content)
      if ((ts as { threw?: string }).threw) threw++
      write({ id: s.name, src: s.content, ts, ms })
    }
  }
  flush()
  console.log(`modules: ${sources.length} sources, ${written} cases, TypeScript threw on ${threw}`)
}

if (stage === 'programs' || stage === 'all') {
  const before = written
  const paths: { name: string; abs: string; base: string }[] = []
  for (const dir of ['examples', 'lib', 'packages/compiler/tests/fixtures']) {
    for (const file of entsFiles(join(repo, dir))) paths.push({ name: relative(repo, file).split(sep).join('/'), abs: file, base: repo })
  }
  if (extra) for (const file of entsFiles(extra)) paths.push({ name: `extra/${relative(extra, file).split(sep).join('/')}`, abs: file, base: resolve(extra, '..') })
  const roots: Program[] = []
  for (const root of paths) {
    // The files the program loads, under /v: every source import of every file, in tests too
    const files: Record<string, string> = {}
    const virtual = (abs: string) => `/v/${relative(root.base, abs).split(sep).join('/')}`
    const load = (abs: string) => {
      if (virtual(abs) in files) return
      let content: string
      try {
        if (!statSync(abs).isFile()) return
        content = readFileSync(abs, 'utf8')
      } catch {
        return
      }
      files[virtual(abs)] = content
      for (const m of content.matchAll(/import\s+"([^"]+)"/g)) if (isSourceImport(m[1])) load(resolveModulePath(m[1], abs))
    }
    load(root.abs)
    if (Object.keys(files).length >= 2) roots.push({ name: root.name, files, entry: virtual(root.abs) })
  }
  roots.push(...testPrograms())
  let programs = 0
  for (const root of roots) {
    if (only && !root.name.includes(only)) continue
    const { files, entry } = root
    programs++
    const size = Object.values(files).reduce((n, c) => n + c.length, 0)
    const count = !withMutants ? 0 : size > 60000 ? Math.ceil(per / 6) : size > 15000 ? Math.ceil(per / 3) : per
    const first = await checkProgram(files, entry)
    write({ id: `program ${root.name}`, files, entry, ...first })
    const random = rng(hash(root.name) ^ seed ^ 0x9e3779b9)
    const paths = Object.keys(files)
    modulePaths = paths.flatMap((path) => [`./${path.replace(/^.*\//, '').replace(/\.ents$/, '')}`, `./${path.replace(/^.*\//, '')}`])
    const seen = new Set<string>()
    for (let n = 0, tries = 0; n < count && tries < count * 8; tries++) {
      // the entry half the time, or else any file it loads
      const path = random() < 0.5 ? entry : paths[Math.floor(random() * paths.length)]
      const made = mutants({ name: `${root.name}:${path}:${tries}`, content: files[path] }, 1)[0]
      if (!made || parses(made.content) === null || seen.has(path + made.content)) continue
      seen.add(path + made.content)
      n++
      const mutated = { ...files, [path]: made.content }
      write({ id: `program ${root.name}~${tries} (${path})`, files: mutated, entry, ...(await checkProgram(mutated, entry)) })
    }
  }
  flush()
  console.log(`programs: ${programs} programs, ${written - before} cases`)
}
console.log(`${written} cases -> ${outPath}`)
