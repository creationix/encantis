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
import { dirname, join } from 'node:path'

// How the library checks the module's memory accesses (each load and store).
// auto:   wasm2c's own choice: guard pages where they work (64-bit, mmap),
//         bounds checks elsewhere.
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
// one on PATH; the runtime from the directory given (--wasm2c-runtime, or
// WASM2C_RUNTIME), else from where wabt installs it beside that program.
export function findWasm2c(given?: string, runtimeGiven?: string): Wasm2c {
  const named = given ?? process.env.WASM2C
  const bin = named ?? Bun.which('wasm2c')
  if (!bin || (named && !existsSync(named) && !Bun.which(named))) {
    throw new LibError(
      named
        ? `wasm2c not found at ${named}`
        : 'wasm2c not found: install wabt, which has it, or give its path with --wasm2c or WASM2C',
    )
  }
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
    `/* Set up by \`encantis lib --checks ${o.checks}\` (encantis ${o.encantisVersion}, ${o.wasm2c.version}).`,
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

  const readme = join(o.outDir, 'README.md')
  writeFileSync(readme, readmeText(o))
  return [...written, readme]
}

// The C files a build compiles: the module's, and the runtime's that no other
// runtime file includes.
export function sources(o: LibOptions): string[] {
  const included = new Set([...o.wasm2c.runtime.values()].flatMap((path) => includesOf(readFileSync(path, 'utf8'))))
  return [`${o.name}.c`, ...[...o.wasm2c.runtime.keys()].filter((f) => f.endsWith('.c') && !included.has(f))]
}

function readmeText(o: LibOptions): string {
  const n = o.name
  return `# ${n}: an Encantis program as a C library

Written by \`encantis lib --checks ${o.checks}\` (encantis ${o.encantisVersion}, ${o.wasm2c.version}).
\`${n}.c\` and \`${n}.h\` are the program, translated from its wasm module by wabt's wasm2c;
the \`wasm-rt*\` files are wasm2c's runtime, set up at the top of \`wasm-rt.h\` for the checks
chosen. Compile the C files with the program (\`cc -O2 -c ${sources(o).join(' ')}\`), and link
one copy of the runtime into a program.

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

Checks (\`--checks\`): \`auto\` is wasm2c's own choice (guard pages on 64-bit, bounds checks
elsewhere); \`guard\` reserves 8 GiB of address space and catches an access out of bounds with
a signal handler, at no cost per access (64-bit only); \`bounds\` checks each access (works
everywhere, slower); \`none\` checks no load or store and does not count the call depth, so an
access out of bounds reads or writes the program's own memory and very deep recursion crashes.
`
}
