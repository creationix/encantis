#!/usr/bin/env bun

import { parse } from '@encantis/compiler/parser'
import { editDistance, testsToRun, typecheck, typecheckProgram, type ProgramCheckResult, type TypeCheckResult } from '@encantis/compiler/checker'
import type { Module } from '@encantis/compiler/ast'
import { buildMeta } from '@encantis/compiler/meta'
import { BuildError, type HostItem, moduleToWat, programToWat, programToWatWithTests } from '@encantis/compiler/codegen'
import { getSourceImports, loadModule } from '@encantis/compiler/loader'
import { bigintReplacer } from '@encantis/compiler/utils'
import { formatEncantis } from '@encantis/compiler/formatter'
import { gotoDefinition, hover, hoverText, documentSymbols, importedAloneAt, signatureHelp, workspaceSymbols } from '@encantis/compiler/queries'
import { LineMap } from '@encantis/compiler/position'
import { inCommentOrQuote } from '@encantis/compiler/comments'
import { wholeName } from '@encantis/compiler/scan'
import { createTestHost } from '@encantis/compiler/test-host'
import { uncheckedPlaces } from '@encantis/compiler/unchecked'
import { unlink } from 'node:fs/promises'
import { basename, join, relative, resolve } from 'node:path'
import { CHECKS, type Checks, findWasm2c, LibError, type LibOptions, libName, sourcesWritten, writeLib } from './lib'
import { BINARYEN_VERSION, brotliSize, gzipSize, messageOf, OptimizeError, type OptimizeMode, optimizeByPlan, type Plan, watToWasm } from './wasm'
import { functionNames, type Mapped, withSourceMap } from './sourcemap'
import { compare, comparisonText, type Measured, measure, sizesOf, sizesText } from './sizes'
import { uriOf } from '@encantis/lsp/src/paths'
import { type Checked, type Place, placesIn, referencesAcross, renameAcross } from './across'

const args = process.argv.slice(2)

// Release builds replace ENCANTIS_VERSION at compile time (bun build --define).
declare const ENCANTIS_VERSION: string | undefined
const version = typeof ENCANTIS_VERSION === 'string' ? ENCANTIS_VERSION : 'dev'

function usage() {
  console.log(`Encantis Compiler

Usage: encantis <command> [options]

Commands:
  check <file>                    Parse and check file for errors
  check <file> --unchecked        List the places where the program is taken at its word
  ast <file> [-o out]             Parse file and output AST as JSON
  meta <file> [-o out]            Generate meta.json (types, symbols, hints)
  compile <file> [-o out]         Compile file to WAT
  wasm <file> [-o out] [-O]       Compile file to WASM binary (-O optimizes)
  wasm <file> --release [--size]  Compile to the smallest WASM binary, or fail
  wasm <file> --functions         List the bytes of each function of the module
  wasm <file> --compare <old.wasm>, --expect <old.wasm>
                                  List the functions that differ from another build's
  lib <file> [-o dir] [--checks auto|guard|bounds|none] [--debug]
                                  Compile the release build to a C library with wabt's wasm2c
                                  (installed separately)
  definition <file>:<line>:<col|name>  Go to definition of symbol
  hover <file>:<line>:<col|name>       Show type info for symbol
  references <file>:<line>:<col|name>  Find all uses of a symbol. A name files share, an export or an
                                  import of it, is looked for in the .ents files of the git
                                  repository that holds the file, or without one, of the file's folder
  symbols [<file|dir>]                 List document or workspace symbols
  signature <file>:<line>:<col|name>   Show function signature
  rename <file>:<line>:<col|name>      List the edits of a rename, and make none. For an exported name,
                                  also those in the files that import it by the same name, looked
                                  for as references does
  run [--check-host] <file> [args...]  Compile and run with WASI (the args after the file are the program's)
  test <file|dir> [--only <name>]      Run inline tests, all of them or those of one name
  fmt <file...>                        Format source files in place
  fmt <file> -o <out|->                Write one file formatted to out (- for stdout)
  fmt --check <file...>                Check formatting without changing
  lsp                                  Run the language server on stdin and stdout

Options:
  -o <file>       Output file (default: stdout; for a.ents, wasm writes a.wasm and lib
                  the directory a-lib, both next to the source)
  -O, --optimize  Optimize with binaryen (-Oz); if it can't, warn and write unoptimized
  --release       Optimize for size, harder than -O; if it can't, exit 1, write nothing
  --strict-opt    With -O: if it can't optimize, exit 1 and write nothing
  --check-host    With compile, wasm, lib, run and test: check that every value the host
                  gives (an export's parameter, an import's result) is of its type, and
                  trap where it isn't: a u8 above 255, a bool not 0 or 1, a u32#N at N or
                  above, an enum's tag no variant has. Off, the host is trusted
  --size          With wasm: print unoptimized, optimized, gzip and brotli sizes;
                  without -o, only measure and write no file
  --functions     With wasm: print the bytes of each function of the module, by its
                  name in the source, largest first, then those of its data, imports,
                  exports and the rest, which add up to the file. A function binaryen
                  inlined is counted in its callers. Without -o, write no file
  --compare <old.wasm>
                  With wasm: print the functions whose bytes are not those they are in
                  another build, each with its bytes before and after, those only in
                  one of the two, and the totals. Functions are matched by name; a
                  build has names if it was made with --source-map, and one without
                  is matched by its exports, its bytes and their order. Without -o,
                  write no file
  --expect <old.wasm>
                  With wasm: --compare, and exit 1 unless the module is the same bytes
  --source-map    With wasm: also write a source map next to the module (a.wasm.map for
                  a.wasm), for a browser's DevTools to show, step through and break in the
                  .ents source. The code is the same as without it, in every mode; the
                  module also gets its functions' names and the map's address
  --unchecked     With check: list each place of the program that nothing checks, in any
                  build: an index of a many-pointer, a length stated for a slice, a
                  pointer made from a number or to another type, and a cast to a range
  --json          Output as JSON (for query commands, --unchecked, --size, --functions, --compare
                  and --expect)
  --checks <mode> With lib: how memory accesses are checked (default auto: guard pages
                  on 64-bit, else bounds checks; none checks no load or store)
  --only <name>   With test: run only the test of this name, as the report prints it, or the
                  tests of the group of this name ('rectangles > one row', 'rectangles')
  --name <name>   With lib: the module's C name (default: the file's name)
  --debug         With lib: translate the unoptimized module, not the release build
  --wasm2c <path>, --wasm2c-runtime <dir>
                  With lib: wasm2c and its runtime (default: wasm2c on PATH, and its runtime beside it)
  -s, --start <rule>  Start rule for parsing (default: Module)
  --help          Show this help
  --version       Show the compiler version and the binaryen it optimizes with
`)
}

if (args[0] === '--version' || args[0] === 'version') {
  console.log(`encantis ${version} (binaryen ${BINARYEN_VERSION})`)
  process.exit(0)
}

const command = args[0]

// Parse remaining arguments
let inputFile: string | undefined
let outputFile: string | undefined
let startRule: string | undefined
let jsonOutput = false
let optimizeMode: OptimizeMode | undefined
let strictOpt = false
let debugBuild = false
let sizeReport = false
let functionsReport = false
let uncheckedReport = false
// The build to compare with, of --compare or --expect
let other: { flag: string; file: string } | undefined
let checks: Checks = 'auto'
let libNameGiven: string | undefined
const only: string[] = []
let wasm2cGiven: string | undefined
let wasm2cRuntimeGiven: string | undefined
let checkHost = false
let sourceMap = false
let help = false
// Where the file is among the arguments: for run, those after it are the program's
let inputIndex = -1

// The value after a flag, or an error that names the flag.
function flagValue(flag: string, i: number): string {
  const value = args[i]
  if (value === undefined || value.startsWith('-')) {
    console.error(`Error: ${flag} requires a value`)
    process.exit(1)
  }
  return value
}

const FLAGS = [...(command === 'fmt' ? ['--check'] : []), '--check-host', '--checks', '--compare', '--debug', '--expect', '--functions', '--help', '--json', '--name', '--only',
  '--optimize', '--release', '--size', '--source-map', '--start', '--strict-opt', '--unchecked', '--wasm2c', '--wasm2c-runtime', '-O', '-o', '-s']

// Ends with an error for a flag there is none of, which names the nearest
function unknownFlag(flag: string): never {
  const [name, value] = flag.split(/=(.*)/s)
  const distance = (f: string) => editDistance(name, f)
  const nearest = FLAGS.reduce((a, b) => (distance(b) < distance(a) ? b : a))
  // (any two short ones are near)
  const near = distance(nearest) <= (name.length > 3 ? 2 : 0)
  const takes = ['--checks', '--compare', '--expect', '--name', '--only', '--start', '--wasm2c', '--wasm2c-runtime', '-o', '-s'].includes(nearest)
  const hint = near ? `did you mean ${nearest}${value && takes ? ` ${value}` : ''}?` : 'encantis --help lists them'
  console.error(`Error: there is no flag ${flag}: ${hint}`)
  process.exit(1)
}

for (let i = 1; i < args.length; i++) {
  if (command === 'run' && inputFile) break
  if (args[i] === '-o') {
    outputFile = args[++i]
    // (a flag after -o is a missing file name, not the file: -o --help)
    if (!outputFile || outputFile.startsWith('--')) {
      console.error('Error: -o requires an output file')
      process.exit(1)
    }
  } else if (args[i] === '-s' || args[i] === '--start') {
    startRule = args[++i]
    if (!startRule || startRule.startsWith('-')) {
      console.error('Error: -s/--start requires a rule name')
      process.exit(1)
    }
  } else if (args[i] === '--json') {
    jsonOutput = true
  } else if (args[i] === '-O' || args[i] === '--optimize') {
    optimizeMode ??= 'optimize'
  } else if (args[i] === '--release') {
    optimizeMode = 'release'
  } else if (args[i] === '--debug') {
    debugBuild = true
  } else if (args[i] === '--strict-opt') {
    strictOpt = true
  } else if (args[i] === '--size') {
    sizeReport = true
  } else if (args[i] === '--functions') {
    functionsReport = true
  } else if (args[i] === '--unchecked') {
    uncheckedReport = true
  } else if (args[i] === '--compare' || args[i] === '--expect') {
    if (other) {
      console.error(`Error: ${other.flag === args[i] ? `${args[i]} takes one file` : '--expect compares too: give one of --compare and --expect'}`)
      process.exit(1)
    }
    other = { flag: args[i], file: flagValue(args[i], ++i) }
  } else if (args[i] === '--check-host') {
    checkHost = true
  } else if (args[i] === '--source-map') {
    sourceMap = true
  } else if (args[i] === '--help') {
    help = true
  } else if (args[i] === '--checks') {
    const mode = flagValue('--checks', ++i)
    if (!(CHECKS as readonly string[]).includes(mode)) {
      console.error(`Error: --checks is one of ${CHECKS.join(', ')}, not ${mode}`)
      process.exit(1)
    }
    checks = mode as Checks
  } else if (args[i] === '--name') {
    libNameGiven = flagValue('--name', ++i)
  } else if (args[i] === '--only') {
    // (any text can be a test's name, also one that begins with -)
    const name = args[++i]
    if (name === undefined) {
      console.error("Error: --only requires a test's name")
      process.exit(1)
    }
    only.push(name)
  } else if (args[i] === '--wasm2c') {
    wasm2cGiven = flagValue('--wasm2c', ++i)
  } else if (args[i] === '--wasm2c-runtime') {
    wasm2cRuntimeGiven = flagValue('--wasm2c-runtime', ++i)
  } else if (args[i].startsWith('-') && command !== 'lsp' && !(command === 'fmt' && args[i] === '--check')) {
    // (an editor gives lsp flags of its own, such as --stdio)
    unknownFlag(args[i])
  } else if (!inputFile) {
    inputFile = args[i]
    inputIndex = i
  }
}

// For run, a --help after the file is the program's, as all that follows it is
if (args.length === 0 || command === '--help' || help) {
  usage()
  process.exit(0)
}

// The language server, for an editor or an agent that starts it as a command.
// It takes no file, and the process is its until it ends it: when the client
// says exit, or closes stdin. (--stdio, which clients often pass, is what it
// does anyway.)
if (command === 'lsp') {
  const { serveStdio } = await import('@encantis/lsp/src/stdio')
  serveStdio()
  await new Promise(() => {})
}

if (only.length > 0 && command !== 'test') {
  console.error('Error: --only is for test')
  process.exit(1)
}

if (uncheckedReport && command !== 'check') {
  console.error('Error: --unchecked is for check')
  process.exit(1)
}

// --strict-opt is a request to optimize; a release build is always strict.
if (strictOpt) optimizeMode ??= 'optimize'
// lib translates the release build, unless told otherwise.
if (debugBuild) {
  if (command !== 'lib') {
    console.error('Error: --debug is for lib (the other commands do not optimize unless asked)')
    process.exit(1)
  }
  if (optimizeMode) {
    console.error('Error: --debug translates the unoptimized module: it does not go with -O, --release or --strict-opt')
    process.exit(1)
  }
} else if (command === 'lib') {
  optimizeMode ??= 'release'
}
if (optimizeMode === 'release') strictOpt = true
// What prints something about the module: without -o, the module is only
// measured, and no file is written
const reports = [...(sizeReport ? ['--size'] : []), ...(functionsReport ? ['--functions'] : []), ...(other ? [other.flag] : [])]
const reportOfWasm = reports.find((flag) => flag !== '--size')
if (reportOfWasm && command !== 'wasm') {
  console.error(`Error: ${reportOfWasm} is for wasm`)
  process.exit(1)
}
// A map belongs to a .wasm file, and is written next to it
if (sourceMap) {
  const why = command !== 'wasm' ? `${command} writes no .wasm file: --source-map is for wasm`
    : outputFile === '-' || outputFile === '/dev/stdout' ? '--source-map writes a file next to the module: give -o a file, not stdout'
    : reports.length > 0 && !outputFile ? `${reports[0]} without -o writes no module for --source-map to map: give -o a file`
    : null
  if (why) {
    console.error(`Error: ${why}`)
    process.exit(1)
  }
}

// Parse file:line:col or file:line:name for query commands
// file:line:col — exact position (1-indexed)
// file:line:name — find symbol `name` on that line (LLM-friendly)
async function parseFilePos(arg: string): Promise<{ file: string; line: number; col: number } | null> {
  const match = arg.match(/^(.+):(\d+):(.+)$/)
  if (!match) return null
  const file = match[1]
  const line = parseInt(match[2]) - 1
  const third = match[3]

  // If third part is all digits, it's a column number
  if (/^\d+$/.test(third)) {
    return { file, line, col: parseInt(third) - 1 }
  }

  // Otherwise it's a symbol name — find it on the specified line
  const source = await Bun.file(file).text()
  const lines = source.split('\n')
  if (line < 0 || line >= lines.length) return null
  // The first place on the line where the name is a whole word of code: not
  // part of a longer name (the n of func), and not in a comment or a string.
  const lineText = lines[line]
  const lineStart = lines.slice(0, line).reduce((n, l) => n + l.length + 1, 0)
  let nameIdx = -1
  for (let at = lineText.indexOf(third); at !== -1; at = lineText.indexOf(third, at + 1)) {
    if (wholeName(lineText, at, third.length) && !inCommentOrQuote(source, lineStart + at)) { nameIdx = at; break }
  }
  if (nameIdx === -1) {
    // A name imported alone is in quotes
    const module = lineText.includes(`"${third}"`) ? parse(source).module : null
    for (let at = lineText.indexOf(`"${third}"`); module && at !== -1; at = lineText.indexOf(`"${third}"`, at + 1)) {
      if (importedAloneAt(module, lineStart + at + 1) === lineStart + at + 1) { nameIdx = at + 1; break }
    }
  }
  if (nameIdx === -1) {
    console.error(`'${third}' not found on line ${line + 1} of ${file}`)
    process.exit(1)
  }
  return { file, line, col: nameIdx }
}

if (!inputFile) {
  console.error('Error: Missing file argument')
  usage()
  process.exit(1)
}

// Writes a file the user asked for, or says why not and ends
async function write(path: string, content: string | Uint8Array) {
  try {
    await Bun.write(path, content)
  } catch (e) {
    console.error(`Error: couldn't write ${path}: ${messageOf(e)}`)
    process.exit(1)
  }
}

// To the file of -o, or to stdout
async function output(content: string) {
  if (outputFile) {
    await write(outputFile, content)
  } else {
    console.log(content)
  }
}

// Read source for non-query commands
let source = ''
let filePath = inputFile
const queryCommands = ['definition', 'hover', 'references', 'signature', 'symbols', 'rename', 'fmt', 'test']
if (!queryCommands.includes(command)) {
  const file = Bun.file(inputFile)
  if (!(await file.exists())) {
    console.error(`Error: File not found: ${inputFile}`)
    process.exit(1)
  }
  source = await file.text()
  filePath = file.name ?? inputFile
}

switch (command) {
  case 'ast': {
    const result = parse(source, { filePath, startRule })

    if (result.errors.length > 0) {
      for (const error of result.errors) {
        const loc = offsetToLineCol(source, error.span.start)
        console.error(
          `${filePath}:${loc.line}:${loc.column}: ${error.shortMessage}`,
        )
        console.error(error.message)
      }
      process.exit(1)
    }

    // Output AST as JSON
    const json = JSON.stringify(result.module, bigintReplacer, 2)
    await output(json)
    break
  }

  case 'check': {
    const entryPath = resolve(inputFile)
    // (what a program is taken at its word for is the program's, without its tests)
    const load = await loadModule(entryPath, { includeTests: !uncheckedReport })

    if (load.errors.length > 0) {
      if (jsonOutput) {
        console.log(JSON.stringify(load.errors.map(e => ({ file: e.filePath, message: e.message }))))
      } else {
        for (const error of load.errors) {
          console.error(`${error.filePath}: ${error.message}`)
        }
      }
      process.exit(1)
    }

    const check = typecheckProgram(load.modules, entryPath, { includeTests: !uncheckedReport })
    if (!jsonOutput && !uncheckedReport) printCheckWarnings(check, load.modules)

    if (check.errors.length > 0) {
      if (jsonOutput) {
        console.log(JSON.stringify(checkDiagnostics(check, load.modules)))
      } else {
        printCheckErrors(check, load.modules)
      }
      process.exit(1)
    }

    if (uncheckedReport) {
      const modules = [...load.modules].map(([path, m]) => [path, check.results.get(path)?.module ?? m.module] as const)
      const sources = new Map<string, { map: LineMap; lines: string[] }>()
      const places = uncheckedPlaces([...modules.filter(([path]) => path === entryPath), ...modules.filter(([path]) => path !== entryPath)], check.results).map(({ path, offset, what }) => {
        let source = sources.get(path)
        if (!source) {
          const text = load.modules.get(path)?.source ?? ''
          source = { map: new LineMap(text), lines: text.split('\n') }
          sources.set(path, source)
        }
        const { line, col } = source.map.offsetToPosition(offset)
        return { file: path, line: line + 1, col: col + 1, what, text: source.lines[line].trim() }
      })
      if (jsonOutput) {
        console.log(JSON.stringify(places))
      } else {
        for (const p of places) console.log(`${relative(process.cwd(), p.file)}:${p.line}:${p.col}: ${p.what}: ${p.text}`)
        const files = new Set(places.map((p) => p.file)).size
        console.log(places.length === 0 ? 'Nothing is unchecked' : `${places.length} unchecked place${places.length > 1 ? 's' : ''} in ${files} file${files > 1 ? 's' : ''}`)
      }
      break
    }

    const moduleCount = load.modules.size
    const declCount = [...load.modules.values()].reduce((sum, m) => sum + m.module.decls.length, 0)
    if (jsonOutput) {
      console.log(JSON.stringify({ ok: true, modules: moduleCount, declarations: declCount, warnings: checkDiagnostics(check, load.modules, 'warnings') }))
    } else {
      console.log(`OK: ${declCount} declarations across ${moduleCount} module${moduleCount > 1 ? 's' : ''}`)
    }
    break
  }

  case 'meta': {
    const result = parse(source, { filePath })

    if (result.errors.length > 0) {
      for (const error of result.errors) {
        const loc = offsetToLineCol(source, error.span.start)
        console.error(
          `${filePath}:${loc.line}:${loc.column}: ${error.shortMessage}`,
        )
        console.error(error.message)
      }
      process.exit(1)
    }

    if (!result.module) {
      console.error('Error: Failed to parse module')
      process.exit(1)
    }

    // Generate meta.json
    const srcPath = `file://./${basename(inputFile)}`
    const { module: metaModule, check: metaCheck, sources } = await checkedInProgram(inputFile, result.module)
    const meta = buildMeta(metaModule, source, { srcPath, checkResult: metaCheck, sources })
    const json = JSON.stringify(meta, bigintReplacer, 2)
    await output(json)
    break
  }

  case 'compile':
  case 'wasm':
  case 'lib': {
    const entryPath = resolve(inputFile)
    // lib needs wasm2c: find it before the program is compiled, so that a missing
    // one is told at once.
    let wasm2c: ReturnType<typeof findWasm2c> | undefined
    if (command === 'lib') {
      try {
        wasm2c = findWasm2c(wasm2cGiven, wasm2cRuntimeGiven)
      } catch (e) {
        if (!(e instanceof LibError)) throw e
        console.error(`Error: ${e.message}`)
        process.exit(1)
      }
    }
    // The build to compare with is read before anything is written: -o may
    // name the same file
    let before: Measured | null = null
    if (other) {
      const file = Bun.file(other.file)
      if (!(await file.exists())) {
        console.error(`Error: ${other.flag}: File not found: ${other.file}`)
        process.exit(1)
      }
      try {
        before = measure(new Uint8Array(await file.arrayBuffer()))
      } catch (e) {
        console.error(`Error: ${other.flag}: ${other.file} is not a wasm module: ${messageOf(e)}`)
        process.exit(1)
      }
    }
    const load = await loadModule(entryPath)

    if (load.errors.length > 0) {
      for (const error of load.errors) {
        console.error(`${error.filePath}: ${error.message}`)
      }
      process.exit(1)
    }

    const check = typecheckProgram(load.modules, entryPath, { includeTests: false })
    printCheckWarnings(check, load.modules)

    if (check.errors.length > 0) {
      printCheckErrors(check, load.modules)
      process.exit(1)
    }

    // The exports and imports with ranges in them, for lib's README and FFI header
    const hosts: HostItem[] = []
    const wat = orBuildError(() => programToWat(load.modules, check.results, entryPath, { hosts, checkHost }), load.modules, entryPath)
    if (wat === null) process.exit(1)

    if (command === 'wasm' || command === 'lib') {
      let unoptimized: Uint8Array
      try {
        unoptimized = await watToWasm(inputFile, wat)
      } catch (e: any) {
        console.error(`WAT error: ${e.message}`)
        process.exit(1)
      }

      let buffer = unoptimized
      let optimized = false
      let plan: Plan | null = null
      if (optimizeMode) {
        try {
          ;({ wasm: buffer, plan } = await optimizeByPlan(unoptimized, optimizeMode))
          optimized = true
          console.error(`Optimized${optimizeMode === 'release' ? ' for release' : ''}: ${unoptimized.length} → ${buffer.length} bytes (${change(unoptimized.length, buffer.length)})`)
        } catch (e) {
          if (!(e instanceof OptimizeError)) throw e
          if (strictOpt) {
            console.error(`Error: ${e.message}`)
            console.error(`Nothing written: ${optimizeMode === 'release' ? '--release' : '--strict-opt'} does not fall back to the unoptimized module`)
            process.exit(1)
          }
          // (a report without -o writes nothing, and only measures it)
          const measured = command === 'wasm' && reports.length > 0 && !outputFile
          console.error(`Warning: ${e.message}; ${measured ? 'measuring' : 'writing'} the unoptimized module (--strict-opt makes this an error)`)
        }
      }

      if (wasm2c) {
        const stem = basename(inputFile).replace(/\.ents$/, '')
        const name = libName(libNameGiven ?? stem)
        const outDir = outputFile ?? beside(inputFile, '-lib')
        try {
          // (-O that could not optimize translated the unoptimized module)
          const build: LibOptions['build'] = optimized && optimizeMode ? optimizeMode : 'debug'
          const lib = { name, outDir, checks, wasm2c, encantisVersion: version, build, hosts, checkHost }
          const files = writeLib(buffer, lib)
          console.error(`Wrote ${files.length} files to ${outDir} (C name ${name}, checks ${checks}): ${files.map((f) => basename(f)).join(', ')}`)
          console.error(`Compile ${sourcesWritten(lib).join(' ')} with the program; ${join(outDir, 'README.md')} says how to call it`)
        } catch (e) {
          if (!(e instanceof LibError)) throw e
          console.error(`Error: ${e.message}`)
          process.exit(1)
        }
        break
      }

      // A report without -o only measures: it writes nothing
      const outPath = outputFile ?? (reports.length > 0 ? null : beside(inputFile, '.wasm'))
      let mapped: Mapped | null = null
      const build = { modules: load.modules, checked: check.results, entry: entryPath, checkHost, wat, unoptimized, wasm: buffer, plan }
      if (outPath && sourceMap) {
        // The module is the build without a map, so it is written also where
        // no map can be, without the map's address
        const mapPath = `${outPath}.map`
        const report = 'Please report this, with the program if you can: https://github.com/creationix/encantis/issues'
        try {
          mapped = await withSourceMap(build, outPath)
          if (mapped.partial.length > 0) console.error(`Warning: the source map leaves out code of ${mapped.partial.join(', ')}, which couldn't be matched with its source. ${report}`)
        } catch (e) {
          console.error(`Warning: no source map could be made, and the module is written without one: ${messageOf(e)}. ${report}`)
        }
        await write(outPath, mapped?.wasm ?? buffer)
        if (mapped) {
          try {
            await Bun.write(mapPath, mapped.map)
          } catch (e) {
            console.error(`Warning: couldn't write the source map, and the module is written without one: ${messageOf(e)}`)
            mapped = null
            await write(outPath, buffer)
          }
        }
        // (an older build's map is not this module's)
        if (!mapped) await unlink(mapPath).catch(() => {})
      } else if (outPath) {
        await write(outPath, buffer)
      }
      if (mapped) console.error(`Wrote ${mapped.wasm.length} bytes to ${outPath} (${mapped.wasm.length - buffer.length} of them function names and the map's address), and its source map to ${outPath}.map`)
      else if (outPath) console.error(`Wrote ${buffer.length} bytes to ${outPath}`)

      // What is said of the module, as text one report after the other, or
      // as one JSON object
      const said: Record<string, unknown> = { file: outPath ?? undefined }
      const text: string[] = []
      if (sizeReport) {
        const sizes = {
          unoptimized: unoptimized.length,
          optimized: optimized ? buffer.length : null,
          gzip: gzipSize(buffer),
          brotli: brotliSize(buffer),
          // What is written, where it is more than was measured
          ...(mapped && { mapped: mapped.wasm.length }),
        }
        Object.assign(said, sizes)
        text.push([
          `unoptimized  ${sizes.unoptimized}`,
          ...(sizes.optimized !== null ? [`optimized    ${sizes.optimized}  ${change(sizes.unoptimized, sizes.optimized)}`] : []),
          `gzip         ${sizes.gzip}`,
          `brotli       ${sizes.brotli}`,
          ...(mapped ? [`mapped       ${mapped.wasm.length}  written, with function names and the map's address; the sizes above are without them`] : []),
        ].join('\n'))
      }
      let differs = false
      if (functionsReport || before) {
        // The functions of the module as it is written, by the names they
        // have in the source: a module with a map has them in it
        let names: (string | null)[] | null | undefined
        if (!mapped) {
          try {
            names = await functionNames(build)
          } catch (e) {
            names = null
            console.error(`Warning: the functions are listed by their numbers, as their names couldn't be found: ${messageOf(e)}`)
          }
        }
        const module = measure(mapped?.wasm ?? buffer, names)
        if (functionsReport) {
          const sizes = sizesOf(module)
          Object.assign(said, sizes)
          text.push(sizesText(sizes))
        }
        if (before && other) {
          const comparison = compare(before, module)
          said.compare = { file: other.file, ...comparison }
          text.push(comparisonText(comparison, other.file))
          differs = !comparison.same
        }
      }
      if (reports.length > 0) console.log(jsonOutput ? JSON.stringify(said) : text.join('\n\n'))
      if (differs && other?.flag === '--expect') {
        console.error(`Error: the module is not the bytes of ${other.file}`)
        process.exit(1)
      }
    } else {
      await output(wat)
    }
    break
  }

  case 'definition':
  case 'hover':
  case 'references':
  case 'signature':
  case 'rename': {
    const pos = inputFile ? await parseFilePos(inputFile) : null
    if (!pos) {
      console.error('Error: expected <file>:<line>:<col>')
      process.exit(1)
    }
    const qSource = await Bun.file(pos.file).text()
    const qResult = parse(qSource, { filePath: pos.file })
    if (qResult.errors.length > 0) {
      console.error(qResult.errors[0].message)
      process.exit(1)
    }
    const { module: qModule, check: qCheck, sources } = await checkedInProgram(pos.file, qResult.module!)
    qResult.module = qModule
    const lineMap = new LineMap(qSource)
    const offset = lineMap.positionToOffset({ line: pos.line, col: pos.col })

    if (command === 'definition') {
      const r = gotoDefinition(qSource, qResult.module!, qCheck, offset)
      if (!r) { console.log('No definition found'); process.exit(1) }
      const place = placesIn(uriOf(resolve(r.file ?? pos.file)), r.file === undefined ? qSource : sources?.get(r.file) ?? '', pos.file)(r.location.offset)
      console.log(jsonOutput ? JSON.stringify({ name: r.name, ...place }) : `${placeText(place)} ${r.name}`)
    } else if (command === 'hover') {
      const r = hover(qSource, qResult.module!, qCheck, offset)
      if (!r) { console.log('No info'); process.exit(1) }
      if (jsonOutput) {
        console.log(JSON.stringify(r))
      } else {
        console.log(hoverText(r))
      }
    } else if (command === 'references') {
      const found = await referencesAcross(pos.file, qSource, { module: qModule, check: qCheck }, offset, notAllLooked)
      if (!found) { console.log('No references found'); process.exit(1) }
      if (jsonOutput) console.log(JSON.stringify(found.map(({ file, line, col }) => ({ file, line, col }))))
      else for (const place of found) console.log(placeText(place))
    } else if (command === 'signature') {
      const r = signatureHelp(qSource, qResult.module!, qCheck, offset)
      if (!r) { console.log('No signature found'); process.exit(1) }
      if (jsonOutput) {
        console.log(JSON.stringify(r))
      } else {
        const params = r.params.map(p => `${p.name}: ${p.type}`).join(', ')
        console.log(`${r.name}(${params}) -> ${r.returnType}`)
      }
    } else if (command === 'rename') {
      const r = await renameAcross(pos.file, qSource, { module: qModule, check: qCheck }, offset, checkedInProgram, notAllLooked)
      if (!r) { console.log('No symbol found'); process.exit(1) }
      if ('refused' in r) { console.error(r.refused); process.exit(1) }
      const { oldName, locations, exports } = r
      if (jsonOutput) {
        console.log(JSON.stringify({ oldName, locations, ...(exports.length > 0 ? { exports } : {}) }))
      } else {
        console.log(`${oldName}: ${locations.length} locations`)
        for (const place of locations) console.log(`  ${placeText(place)}`)
        for (const place of exports) console.log(`  ${placeText(place)} write ${place.insert.trim()} here, to export it by the name it has`)
      }
    }
    break
  }

  case 'symbols': {
    const target = inputFile ?? '.'
    const stat = await Bun.file(target).exists()

    if (stat) {
      // Single file: document symbols
      const sSource = await Bun.file(target).text()
      const sResult = parse(sSource, { filePath: target })
      if (sResult.errors.length > 0) {
        console.error(sResult.errors[0].message)
        process.exit(1)
      }
      const { module: sModule, check: sCheck } = await checkedInProgram(target, sResult.module!)
      sResult.module = sModule
      const lineMap = new LineMap(sSource)
      const syms = documentSymbols(sSource, sResult.module!, sCheck)
      if (jsonOutput) {
        console.log(JSON.stringify(syms.map(s => {
          const p = lineMap.offsetToPosition(s.offset)
          return { ...s, filePath: target, line: p.line + 1, col: p.col + 1 }
        })))
      } else {
        for (const s of syms) {
          const p = lineMap.offsetToPosition(s.offset)
          const exp = s.exported ? ' [exported]' : ''
          console.log(`${target}:${p.line + 1}:${p.col + 1} ${s.kind} ${s.name}${s.type ? `: ${s.type}` : ''}${exp}`)
        }
      }
    } else {
      // Directory: workspace symbols
      const syms = await workspaceSymbols(resolve(target))
      if (jsonOutput) {
        const enriched = await Promise.all(syms.map(async s => {
          const src = await Bun.file(s.filePath!).text()
          const lm = new LineMap(src)
          const p = lm.offsetToPosition(s.offset)
          return { ...s, line: p.line + 1, col: p.col + 1 }
        }))
        console.log(JSON.stringify(enriched))
      } else {
        for (const s of syms) {
          const src = await Bun.file(s.filePath!).text()
          const lm = new LineMap(src)
          const p = lm.offsetToPosition(s.offset)
          const exp = s.exported ? ' [exported]' : ''
          console.log(`${s.filePath}:${p.line + 1}:${p.col + 1} ${s.kind} ${s.name}${s.type ? `: ${s.type}` : ''}${exp}`)
        }
      }
    }
    break
  }

  case 'run': {
    if (!inputFile) { console.error('Error: run requires a file (.ents or .wasm)'); process.exit(2) }

    let buffer: Uint8Array
    if (inputFile.endsWith('.wasm')) {
      if (checkHost) { console.error('Error: --check-host is for a module built from .ents, not a .wasm'); process.exit(2) }
      buffer = new Uint8Array(await Bun.file(resolve(inputFile)).arrayBuffer())
    } else {
      const entryPath = resolve(inputFile)
      const load = await loadModule(entryPath)
      if (load.errors.length > 0) {
        for (const error of load.errors) console.error(`${error.filePath}: ${error.message}`)
        process.exit(1)
      }
      const check = typecheckProgram(load.modules, entryPath, { includeTests: false })
      printCheckWarnings(check, load.modules)
      if (check.errors.length > 0) {
        printCheckErrors(check, load.modules)
        process.exit(1)
      }
      const wat = orBuildError(() => programToWat(load.modules, check.results, entryPath, { checkHost }), load.modules, entryPath)
      if (wat === null) process.exit(1)
      try {
        buffer = await watToWasm(inputFile, wat)
      } catch (e: unknown) {
        console.error(`WAT error: ${(e as Error).message}`)
        process.exit(1)
      }
    }

    const { WASI } = await import('node:wasi')
    const wasi = new WASI({
      version: 'preview1',
      args: [inputFile, ...args.slice(inputIndex + 1)],
      env: process.env as Record<string, string>,
    })
    const compiled = await WebAssembly.compile(buffer)
    // What WASI needs of the module, said before it runs (reference 7.2)
    const exported = new Map(WebAssembly.Module.exports(compiled).map((e) => [e.name, e.kind]))
    if (exported.get('_start') !== 'function') {
      console.error(`Error: ${inputFile} exports no _start function to run: write export "_start" func main()`)
      process.exit(1)
    }
    if (exported.get('memory') !== 'memory') {
      console.error(`Error: ${inputFile} does not export its memory as "memory", which WASI reads: write export memory`)
      process.exit(1)
    }
    let instance: WebAssembly.Instance
    try {
      instance = await WebAssembly.instantiate(compiled, {
        wasi_snapshot_preview1: wasi.wasiImport,
      })
    } catch (e: unknown) {
      console.error(`Error: ${inputFile} did not start: ${(e as Error).message}`)
      process.exit(1)
    }
    try {
      wasi.start(instance)
    } catch (e: unknown) {
      const err = e as { code?: string; exitCode?: number }
      if (err.code === 'ERR_WASI_EXIT') process.exit(err.exitCode ?? 1)
      console.error(`Error: ${inputFile} trapped: ${trapMessage(e)}`)
      process.exit(1)
    }
    break
  }

  case 'test': {
    if (!inputFile) { console.error('Error: test requires a file or directory'); process.exit(2) }
    let testFileArgs = args.slice(1).filter((a, k, all) => !a.startsWith('-') && all[k - 1] !== '--only')

    // Expand directories to .ents files
    const expanded: string[] = []
    for (const arg of testFileArgs) {
      const stat = await Bun.file(arg).exists()
      if (stat) {
        expanded.push(arg)
      } else {
        // Try as directory
        try {
          const { readdir } = await import('fs/promises')
          const { resolve: resolvePath } = await import('path')
          const entries = await readdir(arg, { withFileTypes: true, recursive: true })
          for (const entry of entries) {
            if (entry.name.endsWith('.ents')) {
              expanded.push(resolvePath(entry.parentPath, entry.name))
            }
          }
        } catch {
          expanded.push(arg) // let it fail naturally later
        }
      }
    }
    testFileArgs = expanded

    // With --only, the files that have a test of a name given, and those that
    // do not parse: what they have is not known, and they fail as ever
    const unfound = new Set(only)
    const titles: string[] = []
    if (only.length > 0) {
      const having: string[] = []
      for (const file of testFileArgs) {
        const module = (await Bun.file(file).exists()) ? parse(await Bun.file(file).text()).module : null
        const own = module && testsToRun(module.decls).map((t) => t.title)
        if (!own || own.some((title) => only.some((name) => isNamed(title, name)))) having.push(file)
        titles.push(...(own ?? []))
      }
      for (const name of only) if (titles.some((title) => isNamed(title, name))) unfound.delete(name)
      testFileArgs = having
    }

    let totalPassed = 0
    let totalFailed = 0
    const allResults: { file: string; name: string; pass: boolean; error?: string }[] = []

    for (const testFile of testFileArgs) {
      const entryPath = resolve(testFile)
      const load = await loadModule(entryPath, { includeTests: true })
      if (load.errors.length > 0) {
        for (const error of load.errors) console.error(`${error.filePath}: ${error.message}`)
        totalFailed++
        continue
      }

      const check = typecheckProgram(load.modules, entryPath, { includeTests: true })
      printCheckWarnings(check, load.modules)
      if (check.errors.length > 0) {
        printCheckErrors(check, load.modules)
        totalFailed++
        continue
      }

      // Check if this file has any test blocks before compiling
      const entryMod = load.modules.get(entryPath)
      const hasTests = entryMod?.module.decls.some(d => d.kind === 'TestDecl')
      if (!hasTests) continue

      const program = orBuildError(() => programToWatWithTests(load.modules, check.results, entryPath, undefined, { checkHost }), load.modules, entryPath)
      if (program === null) {
        totalFailed++
        continue
      }
      const { wat, testExports, testTitles, failureSites } = program
      if (testExports.length === 0) continue

      let buffer: Uint8Array
      try {
        buffer = await watToWasm(testFile, wat)
      } catch (e: any) {
        console.error(`${testFile}: WAT error: ${e.message}`)
        totalFailed += testExports.length
        continue
      }

      const mod = await WebAssembly.compile(buffer)
      const source = entryMod?.source ?? ''
      let failedOffset: number | null = null
      const host = createTestHost(mod, (offset) => { failedOffset = offset }, undefined, buffer)
      // A module that does not start (it does not instantiate) runs none of
      // its tests.
      let instance: WebAssembly.Instance
      try {
        instance = await WebAssembly.instantiate(mod, host.imports)
      } catch (e: any) {
        console.error(`${testFile}: the module did not start: ${e.message}`)
        const asked = testTitles.filter((title) => only.length === 0 || only.some((n) => isNamed(title, n)))
        totalFailed += asked.length
        for (const title of asked) allResults.push({ file: testFile, name: title, pass: false, error: `the module did not start: ${e.message}` })
        continue
      }
      host.attach(instance)

      for (const [t, name] of testExports.entries()) {
        const title = testTitles[t]
        if (only.length > 0 && !only.some((n) => isNamed(title, n))) continue
        const fn = instance.exports[name] as Function
        try {
          failedOffset = null
          fn()
          totalPassed++
          allResults.push({ file: testFile, name: title, pass: true })
          console.log(`  pass: ${title}`)
        } catch (e: any) {
          totalFailed++
          let detail = ''
          // What it says of itself: a trap's, what the engine says of it
          let error = failedOffset !== null ? e.message : trapMessage(e)
          if (failedOffset !== null) {
            // The read of a global that is not set, a cast that is not true and
            // an assert of another module's inline function are of the build's
            // list, by -(its place + 1)
            const site = failedOffset < 0 ? failureSites[-failedOffset - 1] : undefined
            const text = site ? load.modules.get(site.path)?.source ?? '' : source
            const loc = offsetToLineCol(text, site ? site.offset : failedOffset)
            const line = text.split('\n')[loc.line - 1]?.trim() ?? ''
            const said = site?.unset !== undefined ? `'${site.unset}' is read before it is set`
              : site?.cast ? `the cast to ${site.cast.type} is not true: the value is ${site.cast.limit === undefined ? '0' : `${site.cast.limit} or more`}`
              : null
            if (said) error = said
            detail = `\n         ${site ? relative(process.cwd(), site.path) : testFile}:${loc.line}: ${said ? `${said}: ` : ''}${line}`
          } else {
            detail = `\n         ${error}`
          }
          allResults.push({ file: testFile, name: title, pass: false, error })
          console.log(`  FAIL: ${title}${detail}`)
        }
      }
    }

    for (const name of unfound) {
      const near = nearTitles(name, titles)
      console.error(`Error: no test is named '${name}'${near.length > 0 ? `. Near it:\n${near.map((title) => `  ${title}`).join('\n')}` : ': without --only, every test is run and listed'}`)
    }
    if (unfound.size > 0 && totalPassed + totalFailed === 0) process.exit(1)
    if (totalPassed + totalFailed === 0) {
      console.log('No tests found')
    } else {
      console.log(`\n${totalPassed} passed, ${totalFailed} failed`)
    }
    if (jsonOutput) {
      console.log(JSON.stringify({ passed: totalPassed, failed: totalFailed, results: allResults }))
    }
    if (totalFailed > 0 || unfound.size > 0) process.exit(1)
    break
  }

  case 'fmt': {
    const checkOnly = args.includes('--check')
    const files = args.slice(1).filter((a, k, all) => a !== '--check' && a !== '-o' && all[k - 1] !== '-o')
    if (files.length === 0) {
      console.error('Error: fmt requires at least one file')
      process.exit(2)
    }
    // With -o, one file is formatted into the output (- for stdout) and is
    // itself left as it is
    if (outputFile !== undefined && !checkOnly) {
      if (files.length !== 1) {
        console.error('Error: fmt -o formats one file')
        process.exit(2)
      }
      const f = Bun.file(files[0])
      if (!(await f.exists())) {
        console.error(`Error: File not found: ${files[0]}`)
        process.exit(2)
      }
      const formatted = formatEncantis(await f.text())
      if (outputFile === '-') process.stdout.write(formatted)
      else await write(outputFile, formatted)
      break
    }

    let dirty = 0
    for (const file of files) {
      const f = Bun.file(file)
      if (!(await f.exists())) {
        console.error(`Error: File not found: ${file}`)
        process.exit(2)
      }
      const source = await f.text()
      const formatted = formatEncantis(source)
      if (source !== formatted) {
        dirty++
        if (checkOnly) {
          console.log(`needs formatting: ${file}`)
        } else {
          await write(file, formatted)
          console.log(`formatted: ${file}`)
        }
      }
    }
    if (checkOnly && dirty > 0) {
      process.exit(1)
    }
    break
  }

  default:
    console.error(`Error: Unknown command: ${command}`)
    usage()
    process.exit(1)
}

// Whether the test of a title is the one a name is given for, or in the group
// it is given for
// The name of what a build writes beside its source: the source's name with
// `.ents` replaced by the ending, or with the ending added where the name has
// no `.ents`, so that nothing is written over the source
function beside(source: string, ending: string): string {
  return source.replace(/(\.ents)?$/, ending)
}

function isNamed(title: string, name: string): boolean {
  return title === name || title.startsWith(`${name} > `)
}

// The tests and groups with a name near one there is none of, nearest first
function nearTitles(name: string, titles: string[]): string[] {
  const all = new Set(titles.flatMap((title) => title.split(' > ').map((_, i, parts) => parts.slice(0, i + 1).join(' > '))))
  const asked = name.toLowerCase()
  const far = (title: string) => {
    const whole = title.toLowerCase()
    if (asked !== '' && whole.includes(asked)) return 0
    return Math.min(...[whole, whole.split(' > ').at(-1) as string].map((t) => editDistance(asked, t)))
  }
  return [...all].map((title) => ({ title, far: far(title) }))
    .filter((t) => t.far <= Math.max(2, asked.length / 3))
    .sort((a, b) => a.far - b.far)
    .slice(0, 5).map((t) => t.title)
}

interface CheckDiagnostic {
  file: string
  line: number
  col: number
  message: string
  // For an error inside an instance of a generic: the calls it was required from
  notes?: { file: string; line: number; col: number; message: string }[]
}

// The check errors of a program (or its warnings), each at its place in the
// module that has it.
function checkDiagnostics(check: ProgramCheckResult, modules: Map<string, { source: string }>, kind: 'errors' | 'warnings' = 'errors'): CheckDiagnostic[] {
  const diagnostics: CheckDiagnostic[] = []
  for (const [path, result] of check.results) {
    // A note can be in another module: the call there that asked for the
    // instance the error is in.
    const at = (offset: number, file = path) => {
      const loc = offsetToLineCol(modules.get(file)?.source ?? '', offset)
      return { file, line: loc.line, col: loc.column }
    }
    for (const error of kind === 'warnings' ? [...result.warnings].sort((a, b) => a.offset - b.offset) : result.errors) {
      const diagnostic: CheckDiagnostic = { ...at(error.offset), message: error.message }
      if (error.notes) diagnostic.notes = error.notes.map((note) => ({ ...at(note.offset, note.path), message: note.message }))
      diagnostics.push(diagnostic)
    }
  }
  return diagnostics
}

// What `write` compiles, or null where a function's code nests deeper than
// wasm text tools read (reference 2.12): that error is printed as a check
// error is, at the function.
function orBuildError<T>(write: () => T, modules: Map<string, { source: string }>, entryPath: string): T | null {
  try {
    return write()
  } catch (e) {
    if (!(e instanceof BuildError)) throw e
    const file = e.path ?? entryPath
    const loc = offsetToLineCol(modules.get(file)?.source ?? '', e.offset)
    console.error(`${file}:${loc.line}:${loc.column}: ${e.message}`)
    return null
  }
}

// file:line:col: message, and under an error inside an instance of a generic
// the calls that asked for the instance:
//   required from file:line:col
function printCheckErrors(check: ProgramCheckResult, modules: Map<string, { source: string }>): void {
  for (const d of checkDiagnostics(check, modules)) {
    console.error(`${d.file}:${d.line}:${d.col}: ${d.message}`)
    for (const note of d.notes ?? []) console.error(`  ${note.message} ${note.file}:${note.line}:${note.col}`)
  }
}

// The warnings of a program, to stderr: file:line:col: warning: message.
// They never fail the command, and are left out where there are errors.
function printCheckWarnings(check: ProgramCheckResult, modules: Map<string, { source: string }>): void {
  if (check.errors.length > 0) return
  for (const d of checkDiagnostics(check, modules, 'warnings')) {
    console.error(`${d.file}:${d.line}:${d.col}: warning: ${d.message}`)
    for (const note of d.notes ?? []) console.error(`  ${note.message} ${note.file}:${note.line}:${note.col}`)
  }
}

// A file and its check for the queries: as part of its program where it
// imports other source files and they can be read, so that what it imports
// is known; else on its own, by the signatures its imports write. The
// checker's tables are keyed by the nodes of the module it checked, which is
// then not the one given.
async function checkedInProgram(
  file: string,
  parsed: Module,
): Promise<Checked & { sources?: Map<string, string> }> {
  if (getSourceImports(parsed, true).length > 0) {
    const load = await loadModule(file, { includeTests: true })
    const check = load.errors.length === 0 ? typecheckProgram(load.modules, load.entry.path, { includeTests: true }) : null
    const result = check?.results.get(load.entry.path)
    if (result) return { module: result.module, check: result, sources: new Map([...load.modules].map(([path, loaded]) => [path, loaded.source])) }
  }
  const check = typecheck(parsed)
  return { module: check.module, check }
}

function placeText({ file, line, col }: Place): string {
  return `${file}:${line}:${col}`
}

function notAllLooked(why: string): void {
  console.error(`Warning: there may be more, as not every file was looked in: ${why}`)
}

// What a test that trapped (divide by zero, out of bounds, unreachable) says
// of it: the engine's message, without where the host called it.
function trapMessage(e: unknown): string {
  const err = e instanceof Error ? e : new Error(String(e))
  return `${err.name}: ${err.message.replace(/ \(evaluating '[^']*'\)$/, '')}`
}

// How much a size changed, as a signed percentage: -45.8%, +0.8%.
function change(before: number, after: number): string {
  const percent = ((after - before) * 100) / before
  return `${percent > 0 ? '+' : ''}${percent.toFixed(1)}%`
}

// Convert byte offset to line:column
function offsetToLineCol(
  source: string,
  offset: number,
): { line: number; column: number } {
  let line = 1
  let column = 1
  for (let i = 0; i < offset && i < source.length; i++) {
    if (source[i] === '\n') {
      line++
      column = 1
    } else {
      column++
    }
  }
  return { line, column }
}
