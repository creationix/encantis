// Runs the markdown spec files in this directory, and the regions of the
// language reference that are marked as spec. See README.md for the format.
//
// UPDATE_SPEC=1 bun test spec   rewrites every ```json ast``` block with the
// AST the compiler produces now; review the diff before committing it.

import { describe, expect, test } from 'bun:test'
import { readdir, readFile, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { parse } from '@encantis/compiler/parser'
import { typecheck, typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { isSourceImport, loadModule } from '@encantis/compiler/loader'
import { runTestsOfFiles, runTestsOfSource, wasmOfWat, watOfSource } from '@encantis/compiler/test-utils'
import type * as AST from '@encantis/compiler/ast'

// compile: the block is in a region whose accepted modules are also compiled.
// knownBug: the issue of a known bug of this compiler that the example, which
// states the right behaviour, does not meet yet (` ```ents known-bug=#123 `).
// checkHost: the example is built with --check-host (` ```ents check-host `).
type Block = {
  lang: string
  meta: string
  content: string
  start: number
  end: number
  line: number
  compile: boolean
  knownBug?: string
  checkHost?: boolean
}
type Section = { title: string; blocks: Block[] }

// Split a markdown file into sections (by heading) of fenced code blocks.
// start/end are the character range of each block's content, for rewriting.
// With regionsOnly, only the blocks between a `<!-- spec:begin -->` line and
// the next `<!-- spec:end -->` line count; `<!-- spec:begin compile -->` also
// marks them to be compiled, in any file.
//
// A marker is an HTML comment, which nothing shows when it is wrong: a
// misspelt one would take its examples out of the test run without a sound.
// So a comment that starts with `spec` and is not one of the three markers, a
// begin inside a region and a begin or end without its partner are errors.
function readSpec(md: string, regionsOnly: boolean): Section[] {
  const sections: Section[] = [{ title: '(top)', blocks: [] }]
  const lines = md.split('\n')
  let offset = 0
  let open: Omit<Block, 'content' | 'end'> | null = null
  let region: { compile: boolean; line: number } | null = null
  lines.forEach((line, i) => {
    const lineEnd = offset + line.length + 1
    const fence = /^```(\S*)\s*(.*)$/.exec(line)
    // Where blocks are read, a fence is three backticks at the start of the
    // line: an indented one, a longer one or one of tildes is a fence to
    // Markdown, and would be a block this reads as prose, unchecked.
    if (!open && (region || !regionsOnly) && /^ {0,3}(`{3,}|~{3,})/.test(line) && !/^```(?!`)/.test(line)) {
      throw new Error(`line ${i + 1}: write the fence as three backticks at the start of the line`)
    }
    if (open) {
      if (line.startsWith('```')) {
        const end = Math.max(open.start, offset - 1)
        if (region || !regionsOnly) {
          sections[sections.length - 1].blocks.push({ ...open, content: md.slice(open.start, end), end })
        }
        open = null
      }
    } else if (fence) {
      // ``` wat, with a space, would be a block of no language, which no case reads
      if (!fence[1] && fence[2].trim()) throw new Error(`line ${i + 1}: write the language right after the fence: \`\`\`${fence[2].trim().split(/\s+/)[0]}`)
      // `known-bug=#N` and `check-host` are words of their own among the
      // fence's, taken out of the rest, which names the rule.
      const words = fence[2].trim().split(/\s+/).filter(Boolean)
      const bug = words.find(w => w.startsWith('known-bug'))
      if (bug && !/^known-bug=#\d+$/.test(bug)) throw new Error(`line ${i + 1}: not a known-bug marker: ${bug}, write known-bug=#123`)
      const checkHost = fence[1] === 'ents' && words.includes('check-host')
      open = {
        lang: fence[1],
        meta: words.filter(w => w !== bug && !(checkHost && w === 'check-host')).join(' '),
        start: lineEnd,
        line: i + 1,
        compile: region?.compile ?? false,
        ...(bug && { knownBug: bug.slice('known-bug='.length) }),
        ...(checkHost && { checkHost }),
      }
    } else {
      const marker = /^<!--\s*spec:(begin|end)\s*(compile)?\s*-->$/.exec(line.trim())
      if (marker?.[1] === 'begin') {
        if (region) throw new Error(`line ${i + 1}: spec:begin inside the region opened at line ${region.line}`)
        region = { compile: marker[2] === 'compile', line: i + 1 }
      } else if (marker && !marker[2]) {
        if (!region) throw new Error(`line ${i + 1}: spec:end without a spec:begin`)
        region = null
      } else if (/^<!--\s*spec\b/i.test(line.trim())) {
        throw new Error(`line ${i + 1}: not a spec marker: ${line.trim()}`)
      }
      const heading = /^#+\s+(.*)$/.exec(line)
      if (heading) sections.push({ title: heading[1], blocks: [] })
    }
    offset = lineEnd
  })
  if (region) throw new Error(`line ${region.line}: spec:begin without a spec:end`)
  // An expectation says what the source before it, under its heading, does:
  // one with no source there would be checked against nothing.
  for (const section of sections) {
    const orphan = section.blocks.find((b, i) => isExpectation(b) && !section.blocks.slice(0, i).some(isSource))
    if (orphan) throw new Error(`line ${orphan.line}: a ${orphan.lang} block with no example before it under its heading`)
  }
  return sections.filter(s => s.blocks.length > 0)
}

// An `ents` block is a source, unless it says what the source before it must
// compile to.
function isSource(block: Block): boolean {
  return block.lang === 'ents' && block.meta !== 'same-wasm'
}
function isExpectation(block: Block): boolean {
  return block.lang === 'errors' || block.lang === 'warnings' || block.lang === 'wat' || (block.lang === 'json' && block.meta.toLowerCase() === 'ast') ||
    (block.lang === 'ents' && block.meta === 'same-wasm')
}

// The AST without source positions, so expectations survive edits elsewhere.
// Byte strings show as text when they're valid UTF-8, and as hex otherwise.
function stripSpans(node: unknown): unknown {
  if (node instanceof Uint8Array) {
    try {
      return new TextDecoder('utf-8', { fatal: true }).decode(node)
    } catch {
      return `x"${Buffer.from(node).toString('hex')}"`
    }
  }
  if (Array.isArray(node)) return node.map(stripSpans)
  if (node && typeof node === 'object') {
    const out: Record<string, unknown> = {}
    for (const [k, v] of Object.entries(node)) {
      if (k === 'span' || k === 'identSpan' || v === undefined) continue
      out[k] = typeof v === 'bigint' ? v.toString() : stripSpans(v)
    }
    return out
  }
  return node
}

// Whether a module, or a test of it, imports another source file.
function hasSourceImport(decls: readonly (AST.Declaration | AST.TestItem)[]): boolean {
  return decls.some(d => (d.kind === 'ImportDecl' && isSourceImport(d.module)) || (d.kind === 'TestDecl' && hasSourceImport(d.children)))
}

// The file that a source's first line names: `// stats.ents`
const fileNamed = (content: string) => /^\/\/ ([\w./-]+\.ents)$/.exec(content.split('\n', 1)[0])?.[1]

// The program of a source that imports other files, each a source above it
// under its heading, the last one of that name, or one of the repository, by
// its path from the page. Null where one that the source itself imports is
// not there, or it imports none: the source is checked alone then.
async function programOf(page: string, above: Block[], content: string, includeTests: boolean) {
  if (!hasSourceImport(parse(content).module?.decls ?? [])) return null
  const texts = new Map<string, string>()
  const files: Record<string, string> = {} // those it is made of
  const put = (text: string, name: string) => texts.set(join(dirname(page), name), text)
  for (const block of above) if (isSource(block)) put(block.content, fileNamed(block.content) ?? '')
  const name = fileNamed(content) ?? 'example.ents'
  put(content, name)
  const path = join(dirname(page), name)
  const load = await loadModule(path, {
    includeTests,
    readFile: async file => {
      const text = texts.get(file) ?? (await readText(file).catch(() => null))
      if (text !== null) files[file] = text
      return text
    },
    realPath: file => file,
  })
  return load.errors.some(e => e.message.startsWith('Module not found') && e.importedFrom === path) ? null : { load, path, files }
}

// The WAT of a source, and of the files that it imports.
async function watOf(page: string, above: Block[], content: string, options: { checkHost: boolean }): Promise<string> {
  const program = await programOf(page, above, content, false)
  if (!program) return watOfSource(content, options)
  const { load, path } = program
  const check = typecheckProgram(load.modules, path, { includeTests: false })
  const errors = [...load.errors, ...check.errors]
  if (errors.length > 0) throw new Error(errors.map(e => e.message).join('\n'))
  return programToWat(load.modules, check.results, path, options)
}

const update = !!process.env.UPDATE_SPEC
const dir = import.meta.dir

// A spec file is read line by line, and a checkout may have CRLF line ends
// (git on Windows): a fence with a word after its language was not seen as
// one, and its closing fence then opened a block that swallowed the markers.
const readText = async (path: string) => (await readFile(path, 'utf8')).replace(/\r\n/g, '\n')
const specFiles = (await readdir(dir)).filter(f => f.endsWith('.md') && f !== 'README.md').sort()
// The site's guide and devlog teach with examples, marked as regions like the
// reference's, so that what they show stays what the compiler does.
const pages = async (folder: string) =>
  (await readdir(join(dir, '..', folder))).filter(f => f.endsWith('.md')).sort().map(f => `${folder}/${f}`)
// Exercise the published examples themselves, including the generic instance
// and the README's imports from the library.
for (const [file, declaration, assertion] of [
  ['docs/grammar.md', 'func sum(comptime', 'sum(&[2:u32, 3, 4]) == 9'],
  ['docs/grammar.md', 'func sum(arr:', 'sum(&[2:i32, -3, 4]) == 3'],
  ['lib/README.md', 'export func total(', 'total(0) == 0 && total(5) == 10'],
]) {
  test(`${file} runs the example with ${declaration}`, async () => {
    const sections = readSpec(await readText(join(dir, '..', file)), false)
    const block = sections.flatMap(s => s.blocks).find(b => b.content.includes(declaration))
    if (!block) throw new Error(`Missing example with ${declaration}`)
    const source = block.content.replaceAll('../lib/', './')
    const library = file === 'lib/README.md' ? {
      'vec.ents': await readText(join(dir, '../lib/vec.ents')),
      'stack.ents': await readText(join(dir, '../lib/stack.ents')),
    } : undefined
    const result = await runTestsOfSource(`${source}\ntest "sum" { assert ${assertion} }`, library)
    expect(result.failed).toEqual([])
  })
}

const specs = [
  ...specFiles.map(file => ({ name: file, path: join(dir, file), regionsOnly: false })),
  { name: 'docs/encantis.md', path: join(dir, '../docs/encantis.md'), regionsOnly: true },
  { name: 'docs/agent-guide.md', path: join(dir, '../docs/agent-guide.md'), regionsOnly: true },
  ...[...(await pages('learn')), ...(await pages('devlog'))].map(name => ({ name, path: join(dir, '..', name), regionsOnly: true })),
]

type Rewrite = { start: number; end: number; text: string }

// Runs one source block against the expectation blocks that follow it, and
// returns the module it compiled to, or null when the case asks for no
// compiling.
//
// An example marked as a known bug states what is right, which this compiler
// does not do yet: the case passes while the example fails, and fails once it
// passes, so that the marker is taken away with the fix. Another
// implementation runs it as any example.
async function runCase(file: string, page: string, above: Block[], block: Block, expectations: Block[], rewrites: Rewrite[]): Promise<Uint8Array | null> {
  if (!block.knownBug) return runExample(file, page, above, block, expectations, rewrites)
  // The WAT of an example that fails says nothing: a stale block would pass.
  if (expectations.some(e => e.lang === 'wat' && e.meta !== 'same-wasm')) throw new Error(`${file}:${block.line}: a known bug's example has no wat block`)
  try {
    await runExample(file, page, above, block, expectations, [])
  } catch {
    return null
  }
  throw new Error(`${file}:${block.line}: known bug ${block.knownBug} is fixed: remove the marker`)
}

async function runExample(file: string, page: string, above: Block[], block: Block, expectations: Block[], rewrites: Rewrite[]): Promise<Uint8Array | null> {
  const rule = block.meta || 'Module'
  const parsed = parse(block.content, { startRule: rule })
  const parseErrors = parsed.errors.map(e => e.message)
  let errors = parseErrors
  let warnings: string[] = []
  const isModule = parseErrors.length === 0 && rule === 'Module'
  const imports = isModule && hasSourceImport((parsed.module as AST.Module).decls)
  const program = isModule ? await programOf(page, above, block.content, true) : null
  // (as the command line prints them, those of a file in the order of its text)
  const warned = (check: { warnings: { message: string; offset: number }[] }) => [...check.warnings].sort((a, b) => a.offset - b.offset).map(w => w.message)
  if (program) {
    const { load, path } = program
    const check = typecheckProgram(load.modules, path, { includeTests: true })
    errors = (load.errors.length > 0 ? load.errors : check.errors).map(e => e.message)
    warnings = [...check.results.values()].flatMap(warned)
  } else if (isModule) {
    // With its text, as the command line checks a file: a message that says
    // where something is says it as line:column of the example.
    const check = typecheck(parsed.module as AST.Module, { source: block.content })
    errors = check.errors.map(e => e.message)
    warnings = warned(check)
  }

  // Each line of a block is a substring of one message, in order.
  const expectSaid = (said: string[], block: Block) => {
    const wanted = block.content.split('\n').map(l => l.trim()).filter(Boolean)
    expect(said.length).toBe(wanted.length)
    for (const [j, w] of wanted.entries()) expect(said[j]).toContain(w)
  }
  const errorBlock = expectations.find(e => e.lang === 'errors')
  if (errorBlock) expectSaid(errors, errorBlock)
  else expect(errors).toEqual([])
  const warningBlock = expectations.find(e => e.lang === 'warnings')
  if (warningBlock) expectSaid(warnings, warningBlock)

  for (const exp of expectations) {
    if (exp.lang !== 'json' || exp.meta.toLowerCase() !== 'ast') continue
    const actual = stripSpans(parsed.module)
    if (update) {
      rewrites.push({ start: exp.start, end: exp.end, text: JSON.stringify(actual, null, 2) })
    } else {
      expect(actual).toEqual(JSON.parse(exp.content))
    }
  }

  // In a compile region, a module that checks must also be valid wasm, and
  // its `test` blocks must pass: valid is not yet right.
  const twin = expectations.find(e => (e.lang === 'ents' || e.lang === 'wat') && e.meta === 'same-wasm')
  // A plain wat block shows part of the module; a wat same-wasm block is all of it
  const shown = expectations.filter(e => e.lang === 'wat' && e.meta !== 'same-wasm')
  const compiles = rule === 'Module' && !errorBlock && (!imports || program)
  if (!twin && shown.length === 0 && !(block.compile && compiles)) return null
  const options = { checkHost: !!block.checkHost }
  const wat = await watOf(page, above, block.content, options)
  const wasm = await wasmOfWat(wat, `${file}:${block.line}`)
  for (const exp of shown) expectWat(wat, exp.content, `${file}:${exp.line}`)
  if (block.compile && (parsed.module as AST.Module).decls.some(d => d.kind === 'TestDecl')) {
    const { ran, failed } = program ? await runTestsOfFiles(program.files, options, program.path) : await runTestsOfSource(block.content, {}, options)
    expect(ran).not.toEqual([])
    expect(failed).toEqual([])
  }
  if (twin) {
    const twinWat = twin.lang === 'wat' ? twin.content : await watOf(page, above, twin.content, { checkHost: !!twin.checkHost })
    const twinWasm = await wasmOfWat(twinWat, `${file}:${twin.line}`)
    if (!Buffer.from(wasm).equals(Buffer.from(twinWasm))) {
      throw new Error(
        `${file}:${block.line} and the same-wasm block at line ${twin.line} compile to different modules:\n${wat}\n${twinWat}`,
      )
    }
  }
  return wasm
}

// A `wat` block after a source shows part of what it compiles to: some of
// the module's top-level forms, each of which must be one of the compiled
// module's. A `(func $name ...)` is compared with the compiled function of
// that name, whole, token for token: strings, names and numbers exactly.
// Whitespace and comments (`;; ...` and `(; ... ;)`, nested) don't count,
// nor does the source offset in the name of a compiler's local or label
// (`$__for_ptr_169`), which an edit above the example moves: those are
// compared by the order their offsets first appear in. The WAT is this
// compiler's text, unoptimized: another implementation can skip it.
type Form = { tokens: string[]; text: string }

// The tokens of WAT text: `(`, `)`, a string as written, and every other
// word (a keyword, a name, a number). Tokens are separated by whitespace,
// a comment or a parenthesis, as the text format requires.
function watTokens(wat: string): { token: string; at: number }[] {
  const tokens: { token: string; at: number }[] = []
  const line = (at: number) => wat.slice(0, at).split('\n').length
  let i = 0
  let joined = false // the last token was a word or a string, which needs a separator before the next
  while (i < wat.length) {
    const c = wat[i]
    if (/\s/.test(c) && !/[ \t\n\r]/.test(c)) {
      throw new Error(`line ${line(i)}: U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0')} is no WAT whitespace: write a space`)
    } else if (/\s/.test(c)) {
      i++
      joined = false
    } else if (wat.startsWith(';;', i)) {
      const end = wat.indexOf('\n', i)
      i = end < 0 ? wat.length : end
      joined = false
    } else if (wat.startsWith('(;', i)) {
      let depth = 0
      const start = i
      do {
        if (wat.startsWith('(;', i)) {
          depth++
          i += 2
        } else if (wat.startsWith(';)', i)) {
          depth--
          i += 2
        } else if (i >= wat.length) {
          throw new Error(`line ${line(start)}: a (; comment that never ends`)
        } else i++
      } while (depth > 0)
      joined = false
    } else if (c === '(' || c === ')') {
      tokens.push({ token: c, at: i++ })
      joined = false
    } else {
      if (joined) throw new Error(`line ${line(i)}: ${tokens[tokens.length - 1].token} and what follows it need a space between them`)
      const start = i
      if (c === '"') {
        i++
        while (i < wat.length && wat[i] !== '"') i += wat[i] === '\\' ? 2 : 1
        if (i >= wat.length) throw new Error(`line ${line(start)}: a string that never ends`)
        i++
      } else {
        while (i < wat.length && !/[\s()";]/.test(wat[i])) i++
        if (i === start) throw new Error(`line ${line(i)}: ${c} starts no token`)
      }
      tokens.push({ token: wat.slice(start, i), at: start })
      joined = true
    }
  }
  return tokens
}

// The forms at a depth: the module's (1) or a block's own (0).
function watForms(wat: string, depth: number): Form[] {
  const forms: Form[] = []
  let level = 0
  let current: string[] = []
  let start = 0
  for (const { token, at } of watTokens(wat)) {
    if (token === '(' && level++ === depth) {
      current = []
      start = at
    }
    if (level > depth) current.push(token)
    else if (level === 0 && token !== ')') throw new Error(`${token} stands outside any form: write the WAT folded, as (i32.add a b)`)
    if (token === ')' && --level === depth) forms.push({ tokens: current, text: wat.slice(start, at + 1) })
    if (level < 0) throw new Error(`unbalanced parentheses in:\n${wat}`)
  }
  if (level !== 0) throw new Error(`unbalanced parentheses in:\n${wat}`)
  return forms
}

// A form's tokens, with the source offset that ends a local or a label the
// compiler makes (`$__for_ptr_181`, `$__min_0_47`) numbered by the order it
// first appears in, each family of names (`$__for_ptr_`) on its own, so an
// example moved in its page still matches. A function's name, and `$__tmp_<n>`,
// whose number is a function's own scratch index and no offset, are as
// written. The number follows a space, which no name holds, so a name written
// with that number is not taken for one.
function normalWat(tokens: string[]): string[] {
  const declared = new Set(tokens.filter((t, i) => tokens[i - 2] === '(' && /^(param|local|block|loop|if)$/.test(tokens[i - 1])))
  const families = new Map<string, Map<string, number>>()
  return tokens.map(t => {
    const name = /^(\$__.*_)(\d+)$/.exec(t)
    if (!name || !declared.has(t) || name[1] === '$__tmp_') return t
    const offsets = families.get(name[1]) ?? new Map<string, number>()
    families.set(name[1], offsets)
    if (!offsets.has(name[2])) offsets.set(name[2], offsets.size)
    return `${name[1]} ${offsets.get(name[2])}`
  })
}

const sameForm = (a: Form, b: Form) => Bun.deepEquals(normalWat(a.tokens), normalWat(b.tokens))
const funcName = (form: Form) => (form.tokens[1] === 'func' ? form.tokens[2] : undefined)

function expectWat(compiled: string, shown: string, where: string) {
  const forms = watForms(compiled, 1)
  let wanted: Form[]
  try {
    wanted = watForms(shown, 0)
  } catch (error) {
    throw new Error(`${where}: ${(error as Error).message}`)
  }
  if (wanted.length === 0) throw new Error(`${where}: the wat block shows no form`)
  const names = wanted.map(funcName).filter(Boolean)
  const twice = names.find((n, i) => names.indexOf(n) !== i)
  if (twice) throw new Error(`${where}: the wat block shows func ${twice} twice`)
  const again = wanted.find((f, i) => !funcName(f) && wanted.slice(0, i).some(g => sameForm(f, g)))
  if (again) throw new Error(`${where}: the wat block shows ${again.text} twice`)
  for (const form of wanted) {
    const name = funcName(form)
    const actual = name ? forms.find(f => funcName(f) === name) : forms.find(f => sameForm(f, form))
    if (!actual) {
      throw new Error(`${where}: the compiled module has no ${name ? `func ${name}` : 'form'} like\n${form.text}\nIt is:\n${compiled}`)
    }
    if (!sameForm(actual, form)) {
      throw new Error(`${where}: func ${name} is not what the compiler writes, which is:\n${actual.text}`)
    }
  }
}

// The source blocks of a section, each with the expectation blocks that
// follow it up to the next source.
function casesOf(section: Section): { block: Block; expectations: Block[] }[] {
  const cases: { block: Block; expectations: Block[] }[] = []
  for (const block of section.blocks) {
    if (isSource(block)) cases.push({ block, expectations: [] })
    else cases[cases.length - 1]?.expectations.push(block)
  }
  return cases
}

for (const { name: file, path, regionsOnly } of specs) {
  const md = await readText(path)
  const rewrites: Rewrite[] = []

  // A file whose markers are wrong is one failing test that says where.
  let sections: Section[] = []
  let unreadable: Error | null = null
  try {
    sections = readSpec(md, regionsOnly)
  } catch (error) {
    unreadable = error as Error
  }

  describe(file, () => {
    test(`${file}: its spec markers are well formed`, () => {
      if (unreadable) throw new Error(`${file}, ${unreadable.message}`)
    })
    for (const section of sections) {
      describe(section.title, () => {
        for (const { block, expectations } of casesOf(section)) {
          const firstLine = block.content.trim().split('\n')[0]
          const bug = block.knownBug ? ` (known bug ${block.knownBug})` : ''
          test(`${file}:${block.line} ${block.meta || 'Module'}${bug}: ${firstLine}`, async () => {
            const above = section.blocks.slice(0, section.blocks.indexOf(block))
            await runCase(file, path, above, block, expectations, rewrites)
          })
        }
      })
    }
  })

  if (update) {
    test(`${file}: write updated ASTs`, async () => {
      let out = md
      for (const r of rewrites.sort((a, b) => b.start - a.start)) {
        out = out.slice(0, r.start) + r.text + out.slice(r.end)
      }
      if (out !== md) await writeFile(path, out)
    })
  }
}

// The runner is what stands behind "the examples of this chapter are run as
// tests", so what it does with a region, a marker and a twin is tested too.
describe('the spec runner', () => {
  const fence = '```'
  const doc = (...parts: string[]) => parts.join('\n\n')
  const module = (source: string, meta = '') => `${fence}ents${meta ? ` ${meta}` : ''}\n${source}\n${fence}`
  const cases = (md: string, regionsOnly = true) => readSpec(md, regionsOnly).flatMap(casesOf)
  const run = (md: string) => Promise.all(cases(md).map((c, i, all) => runCase('test.md', join(dir, 'test.md'), all.slice(0, i).map(c => c.block), c.block, c.expectations, [])))
  const ONE = 'export func f() -> i32 => 1'
  const TWO = 'export func f() -> i32 => 2'

  test('only the blocks of a region count in the reference, and all of them in a spec file', () => {
    const md = doc(module('outside'), '<!-- spec:begin -->', module('inside'), '<!-- spec:end -->', module('after'))
    expect(cases(md).map(c => c.block.content)).toEqual(['inside'])
    expect(cases(md, false).map(c => c.block.content)).toEqual(['outside', 'inside', 'after'])
  })

  test('a compile region marks its blocks, and no others, to be compiled', async () => {
    const md = doc('<!-- spec:begin -->', module(ONE), '<!-- spec:end -->', '<!--  spec:begin   compile  -->', module(TWO), '<!-- spec:end -->')
    expect(cases(md).map(c => c.block.compile)).toEqual([false, true])
    const [checked, compiled] = await run(md)
    expect(checked).toBeNull()
    // `\0asm`: the module went through the assembler and its validator
    expect([...(compiled as Uint8Array).slice(0, 4)]).toEqual([0, 0x61, 0x73, 0x6d])
  })

  test('the tests of a module in a compile region are run', async () => {
    const tested = (expected: number) =>
      run(doc('<!-- spec:begin compile -->', module(`${ONE}\n\ntest "f" {\n  assert f() == ${expected}\n}`), '<!-- spec:end -->'))
    expect((await tested(1))[0]).not.toBeNull()
    await expect(tested(2)).rejects.toThrow()
  })

  test('a marker that is misspelt or has no partner is an error, not a region that silently does not run', () => {
    const region = (begin: string, end = '<!-- spec:end -->') => () => readSpec(doc(begin, module(ONE), end), true)
    expect(region('<!-- spec:begin compile -->')).not.toThrow()
    expect(region('<!-- spec: begin compile -->')).toThrow('not a spec marker')
    expect(region('<!-- spec:begin compiled -->')).toThrow('not a spec marker')
    expect(region('<!-- spec begin -->')).toThrow('not a spec marker')
    expect(region('<!-- Spec:Begin -->')).toThrow('not a spec marker')
    expect(region('<!-- spec:begin -->', '<!-- spec:end compile -->')).toThrow('not a spec marker')
    expect(region('<!-- spec:begin -->', '')).toThrow('spec:begin without a spec:end')
    expect(region('', '<!-- spec:end -->')).toThrow('spec:end without a spec:begin')
    expect(region('<!-- spec:begin -->\n\n<!-- spec:begin compile -->')).toThrow('spec:begin inside the region opened at line 1')
    // Other comments are prose
    expect(region('<!-- a note on the specification -->\n\n<!-- spec:begin -->')).not.toThrow()
  })

  test('a known bug passes while its example fails, and fails once the example passes', async () => {
    const marked = (source: string, errors?: string) =>
      run(doc('<!-- spec:begin compile -->', module(source, 'known-bug=#7'), ...(errors ? [`${fence}errors\n${errors}\n${fence}`] : []), '<!-- spec:end -->'))
    expect(cases(doc('<!-- spec:begin -->', module('42', 'Expr known-bug=#7'), '<!-- spec:end -->'))[0].block).toMatchObject({ meta: 'Expr', knownBug: '#7' })
    // Not the error it should be, and a test that fails: still a bug
    expect((await marked(ONE, 'cannot'))[0]).toBeNull()
    expect((await marked(`${ONE}\n\ntest "f" {\n  assert f() == 2\n}`))[0]).toBeNull()
    // The example now holds: the marker has to go
    await expect(marked(ONE)).rejects.toThrow('known bug #7 is fixed: remove the marker')
    expect(() => cases(doc('<!-- spec:begin -->', module(ONE, 'known-bug=7'), '<!-- spec:end -->'))).toThrow('not a known-bug marker')
  })

  test('a warnings block lists every warning, in the order of the source, and none where it is empty', async () => {
    const says = (source: string, lines: string) => run(doc('<!-- spec:begin -->', module(source), `${fence}warnings\n${lines}\n${fence}`, '<!-- spec:end -->'))
    const two = 'func f(a: u8) -> u16 => a * a\nfunc g() {}'
    await says(two, "'f' is never used\na * a is computed as u8\n'g' is never used")
    await says(ONE, '')
    // (each once, in order, and all of them)
    await expect(says(two, "a * a is computed as u8\n'f' is never used\n'g' is never used")).rejects.toThrow()
    await expect(says(two, "'f' is never used\n'g' is never used")).rejects.toThrow()
    await expect(says(two, '')).rejects.toThrow()
    await expect(says(ONE, "'f' is never used")).rejects.toThrow()
    // Without a block nothing is said of them
    await run(doc('<!-- spec:begin -->', module(two), '<!-- spec:end -->'))
  })

  test('same-wasm compares the bytes of the two modules', async () => {
    const pair = (a: string, b: string) => run(doc('<!-- spec:begin -->', module(a), module(b, 'same-wasm'), '<!-- spec:end -->'))
    expect((await pair(ONE, ONE))[0]).not.toBeNull()
    // Two modules of the same length that differ in one byte
    await expect(pair(ONE, TWO)).rejects.toThrow('compile to different modules')
  })

  test('a wat block must be what the source compiles to, whatever its layout and local names', async () => {
    const shown = (source: string, wat: string) =>
      run(doc('<!-- spec:begin -->', module(source), `${fence}wat\n${wat}\n${fence}`, '<!-- spec:end -->'))
    const source = 'export func f(a: u32, b: u32) -> u32 => a / b'
    // Laid out otherwise, and with a comment
    expect((await shown(source, '(func $f (param $a i32)\n  (param $b i32) (result i32) ;; a / b\n  (i32.div_u\n    (local.get $a) (local.get $b)))'))[0]).not.toBeNull()
    expect((await shown(source, '(export "f" (func $f))'))[0]).not.toBeNull()
    // The offset in a compiler's local may be another, but a name of the program's is as written
    const loop = 'func f(s: []u8) -> u32 {\n  let n: u32 = 0\n  for x in s { n += x }\n  return n\n}'
    const compiled = watOfSource(loop)
    const func = compiled.slice(compiled.indexOf('(func $f'), compiled.lastIndexOf('\n)'))
    expect(func).toContain('$__for_left_')
    expect((await shown(loop, func.replace(/(__for_\w+_)\d+/g, '$1' + '7')))[0]).not.toBeNull()
    await expect(shown(loop, func.replaceAll('$n', '$m'))).rejects.toThrow('func $f is not what the compiler writes')
    await expect(shown(loop, func.replaceAll('__for_left', '__for_right'))).rejects.toThrow('func $f is not what the compiler writes')
    // A block that shows nothing, or instructions outside a form, checks nothing
    await expect(shown(source, ';; nothing')).rejects.toThrow('the wat block shows no form')
    await expect(shown(source, 'local.get $a\nlocal.get $b\ni32.div_u')).rejects.toThrow('stands outside any form')
    // Another instruction, the parameters renamed or swapped, a function or a form it does not have
    await expect(shown(source, '(func $f (param $x i32) (param $y i32) (result i32) (i32.div_u (local.get $x) (local.get $y)))')).rejects.toThrow('func $f is not what the compiler writes')
    await expect(shown(source, '(func $f (param $a i32) (param $b i32) (result i32) (i32.div_s (local.get $a) (local.get $b)))')).rejects.toThrow('func $f is not what the compiler writes')
    await expect(shown(source, '(func $f (param $a i32) (param $b i32) (result i32) (i32.div_u (local.get $b) (local.get $a)))')).rejects.toThrow('func $f is not what the compiler writes')
    await expect(shown(source, '(func $g (result i32) (i32.const 0))')).rejects.toThrow('has no func $g')
    await expect(shown(source, '(export "g" (func $f))')).rejects.toThrow('has no form')
  })

  test('a wat block is read as the text format reads it: comments, strings and separators', async () => {
    const shown = (source: string, wat: string) =>
      run(doc('<!-- spec:begin -->', module(source), `${fence}wat\n${wat}\n${fence}`, '<!-- spec:end -->'))
    const one = 'export func f() -> i32 => 1'
    // A block comment, nested, is a comment; a line comment inside it ends nothing
    expect((await shown(one, '(func $f (result i32) (; a (; nested ;) note ;) (i32.const 1))'))[0]).not.toBeNull()
    await expect(shown(one, '(func $f (result i32) (;; note\n  i32.const 1 ;;) (i32.const 2\n))')).rejects.toThrow('func $f is not what the compiler writes')
    await expect(shown(one, '(func $f (result i32) (; open (i32.const 1))')).rejects.toThrow('a (; comment that never ends')
    // A string is compared byte for byte, spaces too, and so is a name in it
    const data = 'data d = "a ( b"\nexport func f() -> u32 => d.len'
    expect((await shown(data, '(data (i32.const 8) "a ( b")'))[0]).not.toBeNull()
    await expect(shown(data, '(data (i32.const 8) "a (b")')).rejects.toThrow('has no form')
    await expect(shown(one, '(export "F" (func $f))')).rejects.toThrow('has no form')
    // Tokens need a separator; a function is shown once; a name the compiler numbers is not written
    await expect(shown(one, '(func $f (result i32) (i32.const;1))')).rejects.toThrow('need a space between them')
    await expect(shown(one, '(func $f (result i32) (i32.const 1))\n(func $f (result i32) (i32.const 1))')).rejects.toThrow('shows func $f twice')
    const loop = 'func f(s: []u8) -> u32 {\n  let n: u32 = 0\n  for x in s { n += x }\n  return n\n}'
    const compiled = watOfSource(loop)
    const func = compiled.slice(compiled.indexOf('(func $f'), compiled.lastIndexOf('\n)'))
    const offset = /\$__for_ptr_(\d+)/.exec(func)?.[1]
    await expect(shown(loop, func.replaceAll(`$__for_ptr_${offset}`, '$__for_ptr_#0'))).rejects.toThrow('func $f is not what the compiler writes')
  })

  test('a fence with a space before its language is an error, not a block no case reads', () => {
    expect(() => readSpec(doc('<!-- spec:begin -->', module(ONE), `${fence} wat\n(func $f)\n${fence}`, '<!-- spec:end -->'), true)).toThrow('write the language right after the fence: ```wat')
    for (const [open, close] of [[` ${fence}`, ` ${fence}`], [`${fence}\``, `${fence}\``], ['~~~', '~~~']]) {
      expect(() => readSpec(doc('<!-- spec:begin -->', module(ONE), `${open}wat\n(func $f)\n${close}`, '<!-- spec:end -->'), true)).toThrow('write the fence as three backticks at the start of the line')
      // Outside a region it is prose, as any block there
      expect(() => readSpec(doc(`${open}sh\nls\n${close}`, '<!-- spec:begin -->', module(ONE), '<!-- spec:end -->'), true)).not.toThrow()
    }
  })

  test('a wat block renumbers only the locals and labels it declares, and shows each form once, with plain spaces', async () => {
    const shown = (source: string, wat: string) =>
      run(doc('<!-- spec:begin -->', module(source), `${fence}wat\n${wat}\n${fence}`, '<!-- spec:end -->'))
    const wide = 'export func f(a: i8) -> u128 => a to u128'
    const compiled = watOfSource(wide)
    const func = compiled.slice(compiled.indexOf('(func $f'), compiled.indexOf('\n  )', compiled.indexOf('(func $f')) + 4)
    const callee = /call (\$__\w+?_)(\d+)/.exec(func)
    expect((await shown(wide, func))[0]).not.toBeNull()
    expect(callee).not.toBeNull()
    await expect(shown(wide, func.replace((callee as RegExpExecArray)[0], `call ${(callee as RegExpExecArray)[1]}9`))).rejects.toThrow('func $f is not what the compiler writes')
    // A scratch index is as written, and an offset equal to one is no matter
    const scratch = 'export func v(buf: []u8) -> ?[]i32 => buf.i32[..3]'
    const viewed = watOfSource(scratch)
    const v = viewed.slice(viewed.indexOf('(func $v'), viewed.indexOf('\n  )', viewed.indexOf('(func $v')) + 4)
    expect(v).toContain('$__tmp_0')
    expect((await shown(scratch, v))[0]).not.toBeNull()
    await expect(shown(scratch, v.replaceAll('$__tmp_0', '$__tmp_9'))).rejects.toThrow('func $v is not what the compiler writes')
    const offset = /\$__sl_p_(\d+)/.exec(v)?.[1] as string
    expect((await shown(scratch, v.replaceAll(`_${offset}`, '_0')))[0]).not.toBeNull()
    const one = 'export func f() -> i32 => 1'
    await expect(shown(one, '(export "f" (func $f))\n(export "f" (func $f))')).rejects.toThrow('twice')
    await expect(shown(one, '(func $f (result i32)\u00a0(i32.const 1))')).rejects.toThrow('is no WAT whitespace')
  })

  test('an expectation with no example before it under its heading is an error', () => {
    for (const lang of ['wat', 'errors', 'warnings', 'json ast', 'ents same-wasm']) {
      const md = doc('<!-- spec:begin -->', module(ONE), '## Next', `${fence}${lang}\nx\n${fence}`, '<!-- spec:end -->')
      expect(() => readSpec(md, true)).toThrow(`a ${lang.split(' ')[0]} block with no example before it under its heading`)
    }
    // A block of prose, such as a shell command, needs no example
    expect(() => readSpec(doc('<!-- spec:begin -->', `${fence}sh\nls\n${fence}`, module(ONE), '<!-- spec:end -->'), true)).not.toThrow()
  })

  test('a known bug has no wat block, which its failing example would leave unchecked', async () => {
    const md = doc('<!-- spec:begin -->', module(ONE, 'known-bug=#7'), `${fence}wat\n(func $f (result i32) (i32.const 2))\n${fence}`, '<!-- spec:end -->')
    await expect(run(md)).rejects.toThrow("a known bug's example has no wat block")
  })

  test('same-wasm also checks a module written in WAT', async () => {
    const pair = (source: string) => run(doc('<!-- spec:begin -->', module(source), `${fence}wat same-wasm\n${watOfSource(ONE)}\n${fence}`, '<!-- spec:end -->'))
    expect((await pair(ONE))[0]).not.toBeNull()
    await expect(pair(TWO)).rejects.toThrow('compile to different modules')
  })

  test('the reference has its Generics chapter in a compile region', async () => {
    const md = await readText(join(dir, '../docs/encantis.md'))
    const all = cases(md)
    const chapter = md.slice(md.indexOf('\n## 8. Generics'), md.indexOf('\n### 8.6 '))
    const sources = [...chapter.matchAll(/^```ents(?! same-wasm)/gm)].length
    expect(sources).toBeGreaterThanOrEqual(8)
    // Every example of the chapter is a case, the accepted ones are compiled,
    // and the claim of zero cost is a same-wasm pair.
    expect(all.filter(c => chapter.includes(c.block.content))).toHaveLength(sources)
    expect(all.every(c => c.block.compile)).toBe(true)
    expect(all.some(c => c.expectations.some(e => e.meta === 'same-wasm'))).toBe(true)
  })
})
