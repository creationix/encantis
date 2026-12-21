// The `lib` command: a program as a C library, for a native program to link
// instead of loading wasm (an Android or iOS app through dart:ffi, JNI or
// Swift, or a desktop program). wabt's wasm2c translates the program's wasm
// module to C. This file finds wasm2c and its runtime, runs it, and writes the
// files a C build needs, set up for one way of checking memory accesses.
//
// wasm2c is not bundled: it is a native program of wabt, installed separately
// (`apt install wabt`, `brew install wabt`, or a release from
// github.com/WebAssembly/wabt). Its runtime must come from the same wabt, so
// it is looked for beside the wasm2c that runs. Every wabt has wasm-rt.h,
// wasm-rt-impl.h and wasm-rt-impl.c; later ones add files beside them
// (wasm-rt-exceptions.h and wasm-rt-exceptions-impl.c, which wasm_rt_impl_try
// needs, wasm-rt-mem-impl.c, and .inc files the .c files include), so every
// wasm-rt file found is copied, and each one a file includes must be there.

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, dirname, join } from 'node:path'
import type { HostBrand, HostItem, HostRange } from '@encantis/compiler/codegen'

// How the library checks the module's memory accesses (each load and store).
// auto:   wasm2c's own choice: guard pages where they work (64-bit, mmap,
//         a gcc-like compiler), bounds checks elsewhere (MSVC too).
// guard:  guard pages: 8 GiB of address space is reserved for the module's
//         memory, and an access outside it faults; a signal handler turns the
//         fault into a trap. No cost per access. 64-bit only.
// bounds: an explicit check on each access, which traps when it is out of
//         bounds. Works everywhere (32-bit, iOS), and costs some speed.
// none:   no check on loads and stores, and no count of the call depth. As
//         fast as guard pages without their address space or signal handler,
//         but an access out of bounds reads or writes the program's own memory,
//         and very deep recursion crashes. The other traps (unreachable, a
//         failed assert, division by zero) stay.
export type Checks = 'auto' | 'guard' | 'bounds' | 'none'
export const CHECKS: readonly Checks[] = ['auto', 'guard', 'bounds', 'none']

// Why no library was written, in a sentence for the command line.
export class LibError extends Error {}

// The runtime's files every wabt has, and the name of any runtime file.
const RUNTIME_CORE = ['wasm-rt.h', 'wasm-rt-impl.h', 'wasm-rt-impl.c']
const RUNTIME_FILE = /^wasm-rt[\w-]*\.(h|c|inc)$/

// The runtime files another runtime file includes, by name.
function includesOf(text: string): string[] {
  return [...text.matchAll(/^#include "(wasm-rt[^"]*)"/gm)].map((m) => m[1])
}

export interface Wasm2c {
  bin: string
  version: string
  // Each runtime file found, by its name.
  runtime: Map<string, string>
}

// wasm2c and its runtime: the program given (--wasm2c, or WASM2C), else the
// first one on PATH that has its runtime; the runtime from the directory given
// (--wasm2c-runtime, or WASM2C_RUNTIME), else from where wabt installs it
// beside that program. A wasm2c on PATH without its runtime is passed over:
// the npm package wabt puts one in node_modules/.bin, which bun run scripts
// have on PATH before the wabt installed on the system.
export function findWasm2c(given?: string, runtimeGiven?: string): Wasm2c {
  const named = given ?? process.env.WASM2C
  if (named) {
    if (!existsSync(named) && !Bun.which(named)) throw new LibError(`wasm2c not found at ${named}`)
    return wasm2cAt(named, runtimeGiven)
  }
  const found = new Map<string, string>()
  for (const dir of (process.env.PATH ?? '').split(delimiter)) {
    const bin = dir ? Bun.which('wasm2c', { PATH: dir }) : null
    if (bin && !found.has(realpathSync(bin))) found.set(realpathSync(bin), bin)
  }
  if (found.size === 0) throw new LibError('wasm2c not found: install wabt, which has it, or give its path with --wasm2c or WASM2C')
  let first: LibError | null = null
  for (const bin of found.values()) {
    try {
      return wasm2cAt(bin, runtimeGiven)
    } catch (e) {
      if (!(e instanceof LibError)) throw e
      first ??= e
    }
  }
  throw first
}

// The wasm2c at bin, with its runtime
function wasm2cAt(bin: string, runtimeGiven?: string): Wasm2c {
  const run = spawnSync(bin, ['--version'], { encoding: 'utf8' })
  if (run.error || run.status !== 0) throw new LibError(`${bin} --version failed: ${run.error?.message ?? run.stderr.trim()}`)
  const version = run.stdout.trim()

  const real = realpathSync(Bun.which(bin) ?? bin)
  const prefix = dirname(dirname(real))
  // Where wabt puts the runtime, whole directories first.
  const dirs = [
    runtimeGiven ?? process.env.WASM2C_RUNTIME,
    join(prefix, 'src', 'wasm2c'), // Debian: the whole runtime
    join(dirname(real), '..', 'wasm2c'), // a build in wabt's source tree
    join(prefix, 'wasm2c'),
    join(prefix, 'share', 'wabt', 'wasm2c'), // Debian, Homebrew: all but wasm-rt.h
    join(prefix, 'include'), // and wasm-rt.h here
  ].filter((d): d is string => !!d)
  // Each runtime file from the first of these directories that has it.
  const runtime = new Map<string, string>()
  for (const dir of dirs) {
    if (!existsSync(dir)) continue
    for (const file of readdirSync(dir).sort()) {
      if (RUNTIME_FILE.test(file) && !runtime.has(file)) runtime.set(file, join(dir, file))
    }
  }
  const advice = `give the directory of wabt's wasm2c runtime with --wasm2c-runtime or WASM2C_RUNTIME`
  for (const file of RUNTIME_CORE) {
    if (!runtime.has(file)) {
      throw new LibError(`wasm2c's runtime file ${file} was not found beside ${real} (looked in ${dirs.join(', ')}): ${advice}`)
    }
  }
  for (const [file, path] of runtime) {
    for (const inc of includesOf(readFileSync(path, 'utf8'))) {
      if (!runtime.has(inc)) {
        throw new LibError(`wasm2c's runtime is not whole: ${file} includes ${inc}, which is not in ${dirs.join(', ')}: ${advice}`)
      }
    }
  }
  return { bin, version, runtime }
}

// The C name of a library: the module name wasm2c prefixes to everything it
// writes (`w2c_<name>_<export>`), from a file name.
export function libName(stem: string): string {
  const name = stem.replace(/[^A-Za-z0-9_]/g, '_')
  return /^[0-9]/.test(name) ? `_${name}` : name || 'module'
}

// The definitions that set up wasm2c's runtime for a way of checking. They go
// at the top of the library's copy of wasm-rt.h, which every file of the
// library includes, so all of them agree.
export function checksDefines(checks: Checks): string[] {
  switch (checks) {
    case 'auto':
      return []
    case 'guard':
      return ['WASM_RT_MEMCHECK_GUARD_PAGES 1']
    case 'bounds':
      return ['WASM_RT_USE_MMAP 0', 'WASM_RT_MEMCHECK_BOUNDS_CHECK 1']
    case 'none':
      // The runtime allocates the memory as it does for bounds checks (its exact
      // size, no reserved address space); uncheckMemory takes the checks out of
      // the module's code.
      return ['WASM_RT_USE_MMAP 0', 'WASM_RT_MEMCHECK_BOUNDS_CHECK 1', 'WASM_RT_USE_STACK_DEPTH_COUNT 0']
  }
}

// The module's C with the check on each load and store taken out. wasm2c
// writes that check as a macro each access uses (MEMCHECK; MEMCHECK_DEFAULT32
// since wabt 1.0.37), defined twice under `#if WASM_RT_MEMCHECK_GUARD_PAGES`:
// with no check, for guard pages, and with one. That condition is made true
// here, in the module's code only: the runtime still allocates the memory as
// it does for bounds checks. memory.copy and memory.fill keep their one check
// per call.
export function uncheckMemory(c: string): string {
  let found = 0
  const out = c.replace(/^#if WASM_RT_MEMCHECK_GUARD_PAGES[ \t]*\n(?=#define MEMCHECK)/gm, () => {
    found++
    return '#if 1 /* encantis lib --checks none: no check on loads and stores */\n'
  })
  if (found === 0) {
    throw new LibError("--checks none: this wasm2c's output has no MEMCHECK macro to take out; use --checks bounds or guard")
  }
  return out
}

export interface LibOptions {
  name: string
  outDir: string
  checks: Checks
  wasm2c: Wasm2c
  encantisVersion: string
  // The wasm module translated: the release build (the default), binaryen's
  // -Oz (-O), or the unoptimized module (--debug)
  build?: 'release' | 'optimize' | 'debug'
  // The exports and host imports with ranges in them (programToWat's hosts)
  hosts?: readonly HostItem[]
  // Built with --check-host: the module checks the values the host gives
  checkHost?: boolean
}

const WASM_NUMBERS = new Set(['i32', 'i64', 'f32', 'f64'])

// Whether the FFI layer has a function for an export: one that takes and
// gives numbers, at most one (ffiExports)
export function inFfi(item: HostItem): boolean {
  return item.dir === 'export' && item.kind === 'func' && item.results.length <= 1 && [...item.params, ...item.results].every((t) => WASM_NUMBERS.has(t))
}

// Where a range crosses, for the README and the FFI header: `argument 0`
// (\`a0\` in the FFI), `memory at argument 0`, `result`, `global g_x`.
function crossing(item: HostItem, r: HostRange, a: (i: number) => string): string {
  const where = r.at.map((i) => (r.in === 'params' ? a(i) : r.in === 'globals' ? `global ${item.globals[i]}` : item.results.length === 1 ? 'result' : `result ${i}`))
  return `${r.memory ? 'memory at ' : ''}${where.join(', ')}`
}

const span = (r: HostRange) => `0..${r.max - 1n}`

// Whether --check-host checks a range where it comes in: one the host keeps
// in a register, an export's argument or an import's result (not a global,
// not memory)
const checked = (item: HostItem, r: HostRange, checkHost?: boolean) => !!checkHost && item.kind === 'func' && r.keeper === 'host' && !r.memory

// The command that wrote the library, as the user would type it.
function libCommand(o: LibOptions): string {
  const flag = { release: '', optimize: ' -O', debug: ' --debug' }[o.build ?? 'release']
  return `encantis lib --checks ${o.checks}${flag}${o.checkHost ? ' --check-host' : ''}`
}

// The module translated, in words.
function buildText(o: LibOptions): string {
  switch (o.build ?? 'release') {
    case 'release':
      return 'its release wasm module (as `encantis wasm --release` writes it)'
    case 'optimize':
      return 'its wasm module optimized with `-O`'
    case 'debug':
      return 'its unoptimized wasm module (`--debug`: the release build is smaller and faster)'
  }
}

// Writes the library for a wasm module into outDir, and returns the files.
export function writeLib(wasm: Uint8Array, o: LibOptions): string[] {
  mkdirSync(o.outDir, { recursive: true })
  const c = join(o.outDir, `${o.name}.c`)
  const tmp = mkdtempSync(join(tmpdir(), 'encantis-lib-'))
  try {
    const input = join(tmp, `${o.name}.wasm`)
    writeFileSync(input, wasm)
    const run = spawnSync(o.wasm2c.bin, [input, '-n', o.name, '-o', c], { encoding: 'utf8' })
    if (run.error || run.status !== 0) {
      throw new LibError(`wasm2c could not translate the module: ${run.error?.message ?? run.stderr.trim()}`)
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
  if (o.checks === 'none') writeFileSync(c, uncheckMemory(readFileSync(c, 'utf8')))

  const defines = checksDefines(o.checks)
  const banner = [
    `/* Set up by \`${libCommand(o)}\` (encantis ${o.encantisVersion}, ${o.wasm2c.version}).`,
    ' * Every file of this library includes this header first, so all of them',
    ' * agree. Link one copy of this runtime into a program. */',
    ...defines.flatMap((d) => {
      const macro = d.split(' ')[0]
      return [`#ifndef ${macro}`, `#define ${d}`, '#endif']
    }),
    '',
  ].join('\n')
  const written = [c, join(o.outDir, `${o.name}.h`)]
  for (const [file, from] of o.wasm2c.runtime) {
    let text = readFileSync(from, 'utf8')
    if (file === 'wasm-rt.h') text = `${banner}\n${text}`
    // wasm_rt_impl_try uses wasm_rt_set_unwind_target, which a newer wabt
    // declares in wasm-rt-exceptions.h without wasm-rt-impl.h including it.
    if (
      file === 'wasm-rt-impl.h' &&
      o.wasm2c.runtime.has('wasm-rt-exceptions.h') &&
      text.includes('wasm_rt_set_unwind_target') &&
      !text.includes('"wasm-rt-exceptions.h"')
    ) {
      text = text.replace('#include "wasm-rt.h"', '#include "wasm-rt.h"\n#include "wasm-rt-exceptions.h"')
    }
    const to = join(o.outDir, file)
    writeFileSync(to, text)
    written.push(to)
  }

  // The FFI layer, for a module that takes no imports
  const rt = o.wasm2c.runtime.get('wasm-rt.h')
  const rtText = rt === undefined ? '' : readFileSync(rt, 'utf8')
  const threads = rtText.includes('wasm_rt_init_thread') && rtText.includes('wasm_rt_free_thread')
  const ffi = ffiFiles(o.name, readFileSync(join(o.outDir, `${o.name}.h`), 'utf8'), threads, o.hosts, o.checkHost)
  if (!ffi) {
    // A module that had one when written here before, and now takes imports
    for (const ext of ['h', 'c']) rmSync(join(o.outDir, `${o.name}-ffi.${ext}`), { force: true })
  } else {
    for (const [ext, text] of [['h', ffi.h], ['c', ffi.c]] as const) {
      const to = join(o.outDir, `${o.name}-ffi.${ext}`)
      writeFileSync(to, text)
      written.push(to)
    }
  }

  const readme = join(o.outDir, 'README.md')
  writeFileSync(readme, readmeText(o, ffi !== null))
  return [...written, readme]
}

// The C files a build compiles: the module's, and the runtime's that no other
// runtime file includes.
export function sources(o: LibOptions): string[] {
  const included = new Set([...o.wasm2c.runtime.values()].flatMap((path) => includesOf(readFileSync(path, 'utf8'))))
  return [`${o.name}.c`, ...[...o.wasm2c.runtime.keys()].filter((f) => f.endsWith('.c') && !included.has(f))]
}

// The C files a build compiles, the FFI layer's too where there is one.
export function sourcesWritten(o: LibOptions): string[] {
  const ffi = existsSync(join(o.outDir, `${o.name}-ffi.c`)) ? [`${o.name}-ffi.c`] : []
  return [...sources(o), ...ffi]
}

function readmeText(o: LibOptions, ffi: boolean): string {
  const n = o.name
  const files = [...sources(o), ...(ffi ? [`${n}-ffi.c`] : [])]
  return `# ${n}: an Encantis program as a C library

Written by \`${libCommand(o)}\` (encantis ${o.encantisVersion}, ${o.wasm2c.version}).
\`${n}.c\` and \`${n}.h\` are the program, translated from ${buildText(o)} by wabt's wasm2c;
the \`wasm-rt*\` files are wasm2c's runtime, set up at the top of \`wasm-rt.h\` for the checks
chosen.${ffi ? ` \`${n}-ffi.h\` and \`${n}-ffi.c\` are the same exports as plain functions for an FFI.` : ''}
Compile the C files with the program (\`cc -O2 -c ${files.join(' ')}\`), link with \`-lm\`
where the C library keeps its math apart (Linux, Android), and link one copy of the runtime into
a program.
${ffi ? `
## From an FFI (dart:ffi, JNI, Swift, ctypes)

\`${n}-ffi.h\` has one function per export, with fixed-size C types, and an opaque instance:

\`\`\`c
${n}_ffi* p = ${n}_ffi_new();          // NULL if it could not be made
uint32_t r = ${n}_<export>(p, ...);    // 0 if the call trapped, or an earlier one did
if (${n}_ffi_trap(p) != 0) {          // the instance's first trap, 0 for none
  /* ${n}_ffi_trap_text(code) says why; delete the instance and make a new one */
}
${n}_ffi_delete(p);
\`\`\`

Each export catches its own trap, so a trap never ends the process. A trap stays with the
instance: each later call returns 0 without running, so one check after a series of calls sees
a trap in any of them. The runtime is set up on
the first call from each thread; before a thread that called in ends, call
\`${n}_ffi_thread_end()\` on it, which frees what was set up for it (a signal stack with guard
pages). Use an instance from one thread at a time. A Dart isolate that makes its own instance
and calls only that one is enough. An export that takes or gives a host reference, or gives
more than one result, has no FFI function: \`${n}-ffi.h\` names them. Values go in and out as
arguments and results. Where the program gives a pointer or a slice, that is an offset into
its memory (\`${n}_ffi_memory(p)\`, \`${n}_ffi_memory_size(p)\` bytes), whose address can change
when the memory grows. A \`?*T\` is the offset, 0 for none, and a \`?[]T\` the offset and the length, offset
0 for none: a plain pointer is never 0. Build the FFI as a
shared library, for example:

- macOS: \`cc -O2 -shared -fvisibility=hidden -o lib${n}.dylib ${files.join(' ')}\`
- Android (NDK, each ABI): \`$CC -O2 -shared -fPIC -fvisibility=hidden -o lib${n}.so ${files.join(' ')} -lm\`
- iOS: compile the same files into the app or a static framework (\`--checks bounds\`)
- Windows (MSVC): \`cl /O2 /LD /D${n.toUpperCase()}_FFI_DLL ${files.join(' ')} /Fe${n}.dll\` (\`--checks bounds\`)
` : ''}${readmeRanges(o.hosts ?? [], o.checkHost)}
## From C

\`\`\`c
#include "wasm-rt-impl.h"
#include "${n}.h"

wasm_rt_init();                       // once per process
w2c_${n} m;
wasm2c_${n}_instantiate(&m);          // an imported function's module is an argument too
wasm_rt_trap_t trap = wasm_rt_impl_try();
if (trap == WASM_RT_TRAP_NONE) {
  /* call exports: w2c_${n}_<export>(&m, ...) */
} else {
  /* the call trapped: wasm_rt_strerror(trap) says why */
}
wasm2c_${n}_free(&m);
wasm_rt_free();
\`\`\`

A trap jumps back to the last \`wasm_rt_impl_try()\`; with none, it aborts the process. Pointers
and slices in the program are offsets into its own memory (\`w2c_${n}_memory(&m)->data\`), not the
program's pointers: copy data in and out through that memory.

Checks (\`--checks\`): \`auto\` is wasm2c's own choice (guard pages on 64-bit with a gcc-like
compiler, bounds checks elsewhere, MSVC too); \`guard\` reserves 8 GiB of address space and catches an access out of bounds with
a signal handler, at no cost per access (64-bit only); \`bounds\` checks each access (works
everywhere, slower); \`none\` checks no load or store and does not count the call depth, so an
access out of bounds reads or writes the program's own memory and very deep recursion crashes.

Which to use: \`guard\` on 64-bit desktops and Android arm64-v8a and x86_64, where the app may
install a signal handler; \`bounds\` on 32-bit (armeabi-v7a, which has no guard pages), on iOS
(whose apps get far less than 8 GiB of address space), with MSVC (whose guard pages wabt allows
only with \`/DWASM_RT_NONCONFORMING_ALLOW_OOB_READ_ELIMINATION=1\`, under which a read whose value
is not used can be compiled away and not trap), and in a process whose signal handlers belong to
someone else. \`auto\` picks guard pages wherever they compile, so name the checks for
a build that goes to more than one platform.
`
}

// The README's section on the ranges of the exports and imports
function readmeRanges(hosts: readonly HostItem[], checkHost?: boolean): string {
  if (hosts.length === 0) return ''
  const keeper = { host: 'the host', program: 'the program', both: 'both' }
  const rows = hosts.flatMap((item) =>
    item.ranges.map((r) => `| ${item.dir} ${item.kind === 'global' ? 'global ' : ''}${code(item.name)}${item.module === undefined ? '' : ` from ${code(item.module)}`} | ${code(r.path)} | ${crossing(item, r, (i) => `argument ${i}`)} | ${span(r)} (${code(r.type)}) | ${keeper[r.keeper]}${checked(item, r, checkHost) ? ', checked' : ''} |`),
  )
  const trust = checkHost
    ? `Built with \`--check-host\`, the program checks each argument of an export and each
  result of an import where it comes in, and traps on a value out of its range (\`checked\`
  below). It trusts the rest: a value out of its range gives wrong values or a trap, and can
  make the program read or write anywhere in its memory (a memory it imports is the host's too).`
    : `The program trusts them: a value
  out of its range gives wrong values or a trap, and can make the program read or write
  anywhere in its memory (a memory it imports is the host's too).`
  return `
## Ranges

A ranged type, \`u32#6\`, holds only 0 to 5 (reference 7.2). Where the program and the host
pass such a value, ${checkHost ? 'only what the host gives in an argument or a result is checked (`--check-host`)' : 'nothing checks it'}: each side keeps its own promises.

- The host keeps in its range each argument of an export, each result of an import, an
  imported global, and what it writes in an exported global. ${trust}
- The program keeps in its range each result of an export, each argument of an import, and
  what it writes in a global, as long as the host keeps its own: an export
  \`f(i: u32#6) -> u32#6 => i\` given 7 ${checkHost ? 'traps where 7 comes in (`--check-host`)' : 'returns 7'}.
- Both keep what lies in the memory a pointer points to, whichever side gave the pointer, since
  either may write that memory at any time: it is in range while neither writes it out of range.

Arguments are counted from 0 after the instance (\`a0\` in the FFI); one in memory is reached
through the pointer at that argument.

| Export or import | Value | Where | Range | Kept by |
|---|---|---|---|---|
${rows.join('\n')}
`
}

// A Markdown code span around any text
function code(text: string): string {
  const ticks = '`'.repeat(Math.max(0, ...[...text.matchAll(/`+/g)].map((m) => m[0].length)) + 1)
  // (a | in a table's cell is escaped, in a code span too)
  const cell = text.replaceAll('|', '\\|')
  return text.includes('`') ? `${ticks} ${cell} ${ticks}` : `\`${cell}\``
}

// --- The FFI layer ---
//
// wasm2c's own interface needs C to call: a trap is caught with
// wasm_rt_impl_try(), a setjmp macro that the code calling the export must
// itself run, and the instance is a struct whose layout the caller must know.
// An FFI (dart:ffi, JNI, Swift, ctypes) can do neither. So beside it the
// library has <name>-ffi.h and <name>-ffi.c: one plain function per export,
// with fixed-size C types, that catches a trap itself, and an opaque instance
// made and freed by functions. Written from the header wasm2c writes.

// The C type of each value type wasm2c's header uses for an export.
const FFI_TYPES: Record<string, string> = { u32: 'uint32_t', u64: 'uint64_t', f32: 'float', f64: 'double', void: 'void' }

export interface FfiExport {
  // The export's name as wasm2c spells it in C (w2c_<name>_<c>)
  c: string
  result: string
  params: string[]
  // The export's own name, where the header says it in a comment before
  // the function (/* export: 'a-b' */): as written there and with its \XX
  // bytes read, for the header escapes some bytes but not a backslash
  wasm?: string[]
}

// The names a wasm2c comment `/* export: '...' */` can stand for
function exportNames(comment: string): string[] {
  const bytes: number[] = []
  for (let i = 0; i < comment.length; i++) {
    const hex = comment.slice(i + 1, i + 3)
    if (comment[i] === '\\' && /^[0-9A-Fa-f]{2}$/.test(hex)) {
      bytes.push(Number.parseInt(hex, 16))
      i += 2
    } else {
      bytes.push(...new TextEncoder().encode(comment[i]))
    }
  }
  return [...new Set([comment, new TextDecoder().decode(new Uint8Array(bytes))])]
}

// The exported functions the FFI layer can wrap, the exported memory's C
// name, and whether instantiating takes imports; and the exports it leaves
// out (a parameter or result that is no number: a host reference; or more
// than one result, which wasm2c returns as a struct wasm_multi_...).
// wasm2c's own C name of the module is read from the header: it mangles the
// name it is given (my_lib is w2c_my__lib), which differs by version.
export function ffiExports(name: string, header: string): { prefix: string; exports: FfiExport[]; memory: string | null; imports: boolean; skipped: string[]; held: HeldField[] } {
  const exports: FfiExport[] = []
  const skipped: string[] = []
  let memory: string | null = null
  const inst = header.match(/^void wasm2c_([A-Za-z0-9_]+)_instantiate\(([^)]*)\);/m)
  const prefix = inst ? inst[1] : name
  const imports = inst !== null && inst[2].split(',').length > 1
  const decl = new RegExp(`^((?:struct )?[A-Za-z_][A-Za-z0-9_]*\\*?) w2c_${prefix}_([A-Za-z0-9_]+)\\(w2c_${prefix}\\*(?: instance)?((?:, [^,)]+)*)\\);$`, 'gm')
  for (const m of header.matchAll(decl)) {
    const [, result, c, rest] = m
    if (result === 'wasm_rt_memory_t*') {
      memory ??= c
      continue
    }
    const params = rest ? rest.slice(2).split(', ').map((p) => p.trim()) : []
    if (FFI_TYPES[result] && params.every((p) => FFI_TYPES[p] && p !== 'void')) {
      const line = header.slice(header.lastIndexOf('\n', (m.index ?? 0) - 2) + 1, Math.max(0, (m.index ?? 0) - 1))
      const comment = line.match(/^\/\* export: '(.*)' \*\/$/)
      exports.push({ c, result, params, ...(comment && { wasm: exportNames(comment[1]) }) })
    } else {
      skipped.push(c)
    }
  }
  return { prefix, exports, memory, imports, skipped, held: heldFields(prefix, header) }
}

// A memory or a table of the instance, and the runtime's function that frees it.
export interface HeldField {
  field: string
  free: string
}

const FREES: Record<string, string> = {
  wasm_rt_memory_t: 'wasm_rt_free_memory',
  wasm_rt_shared_memory_t: 'wasm_rt_free_memory_shared',
  wasm_rt_funcref_table_t: 'wasm_rt_free_funcref_table',
  wasm_rt_externref_table_t: 'wasm_rt_free_externref_table',
}

// What instantiating allocates, read from the instance's struct in the header:
// its memories and tables.
function heldFields(prefix: string, header: string): HeldField[] {
  const body = header.match(new RegExp(`^typedef struct w2c_${prefix} \\{\\n([^}]*)\\} w2c_${prefix};`, 'm'))
  if (!body) return []
  const held: HeldField[] = []
  for (const [, type, field] of body[1].matchAll(/^\s*([A-Za-z_][A-Za-z0-9_]*) ([A-Za-z_][A-Za-z0-9_]*);$/gm)) {
    if (FREES[type]) held.push({ field, free: FREES[type] })
  }
  return held
}

// The FFI layer's lifecycle functions: <name>_ffi_<one of these>
const FFI_OWN = ['new', 'delete', 'trap', 'trap_text', 'memory', 'memory_size', 'thread_end']

// The ranges of the exports the FFI layer has, for its header: the caller
// keeps an argument's, the program a result's (reference 7.2).
// Each is listed under its function's C name, with the export's own name
// beside it where that differs. A header without the comments that name the
// exports (an older wabt) is matched by what the FFI layer wraps (inFfi).
function ffiRanges(n: string, hosts: readonly HostItem[], exports: readonly FfiExport[], checkHost?: boolean): string {
  const named = exports.some((e) => e.wasm)
  const keepers = { host: 'the caller', program: 'the program', both: 'both' }
  const lines = hosts.flatMap((item) => {
    if (item.dir !== 'export' || item.kind !== 'func') return []
    const e = named ? exports.find((x) => x.wasm?.includes(item.name)) : inFfi(item) ? (exports.find((x) => x.c === item.name) ?? null) : undefined
    if (e === undefined) return []
    const label = e && e.c === item.name ? `${n}_${e.c}` : e ? `${n}_${e.c} (export "${item.name}")` : `export "${item.name}"`
    return item.ranges.map((r) => {
      const where = crossing(item, r, (i) => `a${i}`)
      return ` *   ${label}: ${where}${where === r.path ? '' : ` (${r.path})`} in ${span(r)} (${r.type}), kept by ${keepers[r.keeper]}${checked(item, r, checkHost) ? ', checked' : ''}`
    })
  })
  if (lines.length === 0) return ''
  return `
 *
 * Ranges (reference 7.2): a ranged type, u32#6, holds only 0 to 5, and
${checkHost ? ` * the program checks each argument (built with --check-host): one out of
 * its range traps (checked below).` : ` * nothing checks it. The caller keeps each argument in its range: one out
 * of its range gives wrong values or a trap.`} The program keeps each result
 * in its range, as long as the caller kept its own. Both keep what lies in
 * the memory a pointer points to, since either may write it.
${lines.join('\n')}`
}

// threads: whether the runtime sets up a thread of its own (wasm_rt_init_thread,
// wabt 1.0.35 and later); an older one is set up on the first thread only.
export function ffiFiles(name: string, header: string, threads = true, hosts: readonly HostItem[] = [], checkHost = false): { h: string; c: string } | null {
  const { prefix: w, exports, memory, imports, skipped, held } = ffiExports(name, header)
  if (imports) return null
  const n = name
  const T = (t: string) => FFI_TYPES[t]
  // A brand is a C type of its own name (reference 2.13): <n>_RopeId, a
  // typedef of the type it is of, which nothing checks. Each brand of the
  // program is one, whatever an importer calls it; brands of one name, of
  // several modules, are each named with their module too: <n>_ropes_RopeId.
  const named = exports.some((e) => e.wasm)
  const brandsOf = new Map(hosts.flatMap((item) => {
    if (!item.brands || item.dir !== 'export' || item.kind !== 'func') return []
    const e = named ? exports.find((x) => x.wasm?.includes(item.name)) : inFfi(item) ? exports.find((x) => x.c === item.name) : undefined
    return e ? [[e, item.brands] as const] : []
  }))
  const homes = new Map<string, Set<string>>()
  for (const b of [...brandsOf.values()].flatMap((bs) => [...bs.params, ...bs.results])) if (b) homes.set(b.name, (homes.get(b.name) ?? new Set()).add(b.home))
  const cName = (s: string) => s.replace(/[^A-Za-z0-9_]/g, '_')
  const typedefs = new Map<string, string>()
  const C = (e: FfiExport, t: string, brand: HostBrand | null | undefined) => {
    if (!brand) return T(t)
    const file = brand.home.slice(brand.home.lastIndexOf('/') + 1).replace(/\.ents$/, '')
    const own = (homes.get(brand.name)?.size ?? 1) > 1 ? `${n}_${cName(file)}_${cName(brand.name)}` : `${n}_${cName(brand.name)}`
    typedefs.set(own, T(t))
    return own
  }
  const args = (e: FfiExport) => e.params.map((p, i) => `, ${C(e, p, brandsOf.get(e)?.params[i])} a${i}`).join('')
  const sig = (e: FfiExport) => `${C(e, e.result, brandsOf.get(e)?.results[0])} ${n}_${e.c}(${n}_ffi* p${args(e)})`
  const signatures = exports.map((e) => `${n.toUpperCase()}_FFI_API ${sig(e)};`)
  const declarations = `${[...typedefs].map(([name, base]) => `typedef ${base} ${name};\n`).join('')}${signatures.join('\n')}`
  for (const e of exports) {
    // ${n}_ffi is the instance's type, and ${n}_ffi_<own> its functions
    if (e.c === 'ffi' || FFI_OWN.some((o) => `ffi_${o}` === e.c)) {
      throw new LibError(`the export ${e.c} has the name of ${e.c === 'ffi' ? 'the FFI layer\'s instance type' : 'a function of the FFI layer'} (${n}_${e.c})`)
    }
  }
  const h = `/* ${n}-ffi.h: the program's exports as plain C functions, for an FFI
 * (dart:ffi, JNI, Swift, ctypes) or C. Written by encantis lib${checkHost ? ` --check-host:
 * each value an export is given is checked to be of its type (a u8 at
 * most 255, a bool 0 or 1, a u32#6 below 6), and a call given one that is
 * not traps` : ''}.
 *
 * ${n}_ffi_new() makes an instance (NULL if that fails); each export is a
 * function of the instance and the export's own arguments. A call that traps
 * returns 0, and ${n}_ffi_trap() says why (0 while the instance has not
 * trapped). The trap stays: every later call of the instance returns 0
 * without running, so checking once after many calls is enough; delete the
 * instance and make a new one to go on. An instance is
 * used by one thread at a time; ${threads ? 'each thread that calls one is set up for the\n * runtime on its first call' : "this wabt's runtime is set up for the first thread that\n * calls in, and only that one may"}.${skipped.length > 0 ? `\n *\n * Left out (an argument or result that is no number, or more than one
 * result): ${skipped.join(', ')}.` : ''}${ffiRanges(n, hosts, exports, checkHost)}
 */
#ifndef ${n.toUpperCase()}_FFI_H_
#define ${n.toUpperCase()}_FFI_H_

#include <stdint.h>

#if defined(_WIN32) && defined(${n.toUpperCase()}_FFI_DLL)
#define ${n.toUpperCase()}_FFI_API __declspec(dllexport)
#elif defined(__GNUC__) || defined(__clang__)
#define ${n.toUpperCase()}_FFI_API __attribute__((visibility("default")))
#else
#define ${n.toUpperCase()}_FFI_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ${n}_ffi ${n}_ffi;

${n.toUpperCase()}_FFI_API ${n}_ffi* ${n}_ffi_new(void);
${n.toUpperCase()}_FFI_API void ${n}_ffi_delete(${n}_ffi* p);
/* The instance's trap: 0 for none, else wasm2c's code for its first trap */
${n.toUpperCase()}_FFI_API int32_t ${n}_ffi_trap(const ${n}_ffi* p);
/* What a trap code means, in English */
${n.toUpperCase()}_FFI_API const char* ${n}_ffi_trap_text(int32_t trap);
/* Frees what the runtime set up for the calling thread. Call it before a
 * thread that called in ends (a worker, an isolate's thread), when its
 * instances are no longer used; a later call on the thread sets it up again. */
${n.toUpperCase()}_FFI_API void ${n}_ffi_thread_end(void);
${memory ? `/* The program's memory: pointers and slices it gives are offsets into it.
 * The address can change when the memory grows. */
${n.toUpperCase()}_FFI_API uint8_t* ${n}_ffi_memory(${n}_ffi* p);
${n.toUpperCase()}_FFI_API uint64_t ${n}_ffi_memory_size(${n}_ffi* p);
` : ''}
${declarations}

#ifdef __cplusplus
}
#endif

#endif
`
  const c = `/* ${n}-ffi.c: see ${n}-ffi.h. Written by encantis lib. */
#include <stdlib.h>
#if defined(_WIN32)
#include <windows.h>
#endif
#include "wasm-rt-impl.h"
#include "${n}.h"
#include "${n}-ffi.h"

struct ${n}_ffi {
  w2c_${w} m;
  int32_t trap;
};

/* (A wabt before 1.0.33 has no WASM_RT_THREAD_LOCAL) */
#ifndef WASM_RT_THREAD_LOCAL
#if defined(_MSC_VER)
#define WASM_RT_THREAD_LOCAL __declspec(thread)
#else
#define WASM_RT_THREAD_LOCAL __thread
#endif
#endif

/* The runtime is set up once per process, and once per other thread that
 * calls in. */
static WASM_RT_THREAD_LOCAL int thread_ready;
static void init_process(void) {
  wasm_rt_init();
  thread_ready = 1;
}
#if defined(_WIN32)
static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK init_once(PINIT_ONCE o, PVOID a, PVOID* c) {
  (void)o; (void)a; (void)c;
  init_process();
  return TRUE;
}
#else
#include <pthread.h>
static pthread_once_t once = PTHREAD_ONCE_INIT;
#endif
static void ready(void) {
  if (thread_ready) return;
#if defined(_WIN32)
  InitOnceExecuteOnce(&once, init_once, NULL, NULL);
#else
  pthread_once(&once, init_process);
#endif
${threads ? `  if (!thread_ready) {
    wasm_rt_init_thread();
    thread_ready = 1;
  }` : '  thread_ready = 1;'}
}

/* What the runtime set up for this thread (with guard pages,
 * a signal stack). Not done when a thread ends by itself: the runtime
 * keeps that in thread-local storage, which a platform may free first. */
void ${n}_ffi_thread_end(void) {
${threads ? `  if (!thread_ready) return;
  wasm_rt_free_thread();
  thread_ready = 0;` : '  /* this wabt sets up the first thread only, and nothing for it */'}
}

/* What instantiating allocated before it trapped (a data or element segment
 * that does not fit). Its memories and tables are allocated one by one, into
 * an instance that starts zeroed, so one with no data was not allocated, and
 * is not freed (wasm2c_${w}_free() frees each; with guard pages, a wabt that
 * frees a memory that was never mapped unmaps its reservation from address 0). */
static void free_started(w2c_${w}* m) {
${held.map((f) => `  if (m->${f.field}.data) ${f.free}(&m->${f.field});\n`).join('') || '  (void)m;\n'}}

${n}_ffi* ${n}_ffi_new(void) {
  ready();
  /* volatile: set before wasm_rt_impl_try(), a setjmp, and read after a trap */
  ${n}_ffi* volatile p = calloc(1, sizeof(${n}_ffi));
  if (!p) return NULL;
  if (wasm_rt_impl_try() != WASM_RT_TRAP_NONE) {
    free_started(&p->m);
    free(p);
    return NULL;
  }
  wasm2c_${w}_instantiate(&p->m);
  return p;
}

void ${n}_ffi_delete(${n}_ffi* p) {
  if (!p) return;
  wasm2c_${w}_free(&p->m);
  free(p);
}

int32_t ${n}_ffi_trap(const ${n}_ffi* p) { return p->trap; }

const char* ${n}_ffi_trap_text(int32_t trap) { return wasm_rt_strerror((wasm_rt_trap_t)trap); }
${memory ? `
uint8_t* ${n}_ffi_memory(${n}_ffi* p) { return w2c_${w}_${memory}(&p->m)->data; }

uint64_t ${n}_ffi_memory_size(${n}_ffi* p) { return w2c_${w}_${memory}(&p->m)->size; }
` : ''}${exports.map((e) => `
${sig(e)} {
  ready();
  if (p->trap != WASM_RT_TRAP_NONE) return${e.result === 'void' ? '' : ' 0'}; /* trapped before: it stays so */
${e.result === 'void' ? '' : `  volatile ${T(e.result)} r = 0;\n`}  p->trap = (int32_t)wasm_rt_impl_try();
  if (p->trap == WASM_RT_TRAP_NONE) ${e.result === 'void' ? '' : 'r = '}w2c_${w}_${e.c}(&p->m${e.params.map((_, i) => `, a${i}`).join('')});
${e.result === 'void' ? '' : '  return r;\n'}}
`).join('')}`
  return { h, c }
}
