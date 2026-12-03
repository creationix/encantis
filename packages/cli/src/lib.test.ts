// `encantis lib`: the parts that need no wasm2c everywhere, and the whole
// command, compiled with a C compiler and run, where wasm2c and cc are
// installed (CI installs wabt on Linux).

import { describe, expect, test } from 'bun:test'
import { chmod, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { CHECKS, checksDefines, findWasm2c, LibError, libName, sources, uncheckMemory } from './lib'

const CLI = join(import.meta.dir, 'cli.ts')

describe('lib without wasm2c', () => {
  test('a file name becomes a C name', () => {
    expect(libName('demo')).toBe('demo')
    expect(libName('my-lib.v2')).toBe('my_lib_v2')
    expect(libName('2d')).toBe('_2d')
  })

  test('each way of checking sets up the runtime', () => {
    expect(checksDefines('auto')).toEqual([])
    expect(checksDefines('guard')).toEqual(['WASM_RT_MEMCHECK_GUARD_PAGES 1'])
    expect(checksDefines('bounds')).toEqual(['WASM_RT_USE_MMAP 0', 'WASM_RT_MEMCHECK_BOUNDS_CHECK 1'])
    expect(checksDefines('none')).toContain('WASM_RT_USE_STACK_DEPTH_COUNT 0')
  })

  // How each wabt writes the check on a load or store (from its
  // src/template/wasm2c.declarations.c): none makes its guard-pages branch,
  // which has no check, the one compiled.
  const forms: Record<string, string> = {
    '1.0.34': '#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define MEMCHECK(mem, a, t)\n#else\n#define MEMCHECK(mem, a, t) RANGE_CHECK(mem, a, sizeof(t))\n#endif',
    '1.0.36':
      '#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define MEMCHECK(mem, a, t) WASM_RT_CHECK_BASE(mem);\n#else\n#define MEMCHECK(mem, a, t) \\\n  WASM_RT_CHECK_BASE(mem);  \\\n  RANGE_CHECK(mem, a, sizeof(t))\n#endif',
    '1.0.39':
      '#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define MEMCHECK_DEFAULT32(mem, a, t) WASM_RT_CHECK_BASE(mem);\n#else\n#define MEMCHECK_DEFAULT32(mem, a, t)                \\\n  WASM_RT_CHECK_BASE(mem);                           \\\n  if (UNLIKELY(a + (uint64_t)sizeof(t) > mem->size)) \\\n    TRAP(OOB);\n#endif',
  }
  for (const [version, form] of Object.entries(forms)) {
    test(`none takes the check out of each load and store (wabt ${version})`, () => {
      const out = uncheckMemory(`#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define OTHER 1\n#endif\n${form}`)
      expect(out).toContain('#if 1 /* encantis lib --checks none: no check on loads and stores */\n#define MEMCHECK')
      expect(out).toContain('#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define OTHER 1')
    })
  }

  test('none refuses code with no check it knows', () => {
    expect(() => uncheckMemory('int main(void) { return 0; }')).toThrow(LibError)
  })

  test('a check mode that does not exist is an error', () => {
    const run = Bun.spawnSync([process.execPath, CLI, 'lib', 'x.ents', '--checks', 'some'])
    expect(run.exitCode).toBe(1)
    expect(run.stderr.toString()).toContain(`--checks is one of ${CHECKS.join(', ')}, not some`)
  })

  test('a wasm2c that is not there is told before anything is compiled', () => {
    const run = Bun.spawnSync([process.execPath, CLI, 'lib', join(import.meta.dir, 'cli.ts'), '--wasm2c', '/no/such/wasm2c'])
    expect(run.exitCode).toBe(1)
    expect(run.stderr.toString()).toContain('wasm2c not found at /no/such/wasm2c')
  })
})

// wabt's runtime as a release of 1.0.39 lays it out: wasm-rt.h under include/,
// the rest under share/wabt/wasm2c/, with a .c file of its own
// (wasm-rt-mem-impl.c) and .inc files that .c files include. The wasm2c here
// is a script that only says its version.
describe.skipIf(process.platform === 'win32')('finding the runtime of a newer wabt', () => {
  async function install(withInc: boolean) {
    const prefix = await mkdtemp(join(tmpdir(), 'encantis-wabt-'))
    await mkdir(join(prefix, 'bin'))
    await mkdir(join(prefix, 'include'))
    await mkdir(join(prefix, 'share', 'wabt', 'wasm2c'), { recursive: true })
    const bin = join(prefix, 'bin', 'wasm2c')
    await writeFile(bin, '#!/bin/sh\necho 1.0.39\n')
    await chmod(bin, 0o755)
    const share = join(prefix, 'share', 'wabt', 'wasm2c')
    await writeFile(join(prefix, 'include', 'wasm-rt.h'), '/* wasm-rt.h */\n')
    await writeFile(join(prefix, 'include', 'wasm-rt-exceptions.h'), '#include "wasm-rt.h"\n')
    await writeFile(join(share, 'wasm-rt-impl.h'), '#include "wasm-rt.h"\n')
    await writeFile(join(share, 'wasm-rt-impl.c'), '#include "wasm-rt-impl.h"\n#include "wasm-rt-impl-tableops.inc"\n')
    await writeFile(join(share, 'wasm-rt-mem-impl.c'), '#include "wasm-rt-impl.h"\n#include "wasm-rt-mem-impl-helper.inc"\n')
    await writeFile(join(share, 'wasm-rt-exceptions-impl.c'), '#include "wasm-rt-exceptions.h"\n')
    if (withInc) {
      await writeFile(join(share, 'wasm-rt-impl-tableops.inc'), '/* tables */\n')
      await writeFile(join(share, 'wasm-rt-mem-impl-helper.inc'), '/* memory */\n')
    }
    return { prefix, bin }
  }

  test('every runtime file is found, and the .c files no file includes are the ones to compile', async () => {
    const { prefix, bin } = await install(true)
    try {
      const w = findWasm2c(bin)
      expect(w.version).toBe('1.0.39')
      expect([...w.runtime.keys()].sort()).toEqual([
        'wasm-rt-exceptions-impl.c',
        'wasm-rt-exceptions.h',
        'wasm-rt-impl-tableops.inc',
        'wasm-rt-impl.c',
        'wasm-rt-impl.h',
        'wasm-rt-mem-impl-helper.inc',
        'wasm-rt-mem-impl.c',
        'wasm-rt.h',
      ])
      expect(sources({ name: 'demo', outDir: prefix, checks: 'auto', wasm2c: w, encantisVersion: 'dev' }).sort()).toEqual([
        'demo.c',
        'wasm-rt-exceptions-impl.c',
        'wasm-rt-impl.c',
        'wasm-rt-mem-impl.c',
      ])
    } finally {
      await rm(prefix, { recursive: true, force: true })
    }
  })

  test('a runtime without a file its .c files include is an error that names it', async () => {
    const { prefix, bin } = await install(false)
    try {
      expect(() => findWasm2c(bin)).toThrow('wasm-rt-impl.c includes wasm-rt-impl-tableops.inc, which is not in')
    } finally {
      await rm(prefix, { recursive: true, force: true })
    }
  })
})

// A program with data, a checked index, and a read at any address, which is
// out of bounds at 0xFFFFFFF0.
const DEMO = `data table = [3:u32, 1, 4, 1, 5, 9, 2, 6]

export func sum() -> (t: u32) {
  for x in table { t += x }
}

export func at(i: u32) -> u32 => table[i] ?? 0

export func peek(p: u32) -> u32 => (p as *u32).*
`

const MAIN = `#include <stdio.h>
#include "wasm-rt-impl.h"
#include "demo.h"

int main(void) {
  wasm_rt_init();
  w2c_demo m;
  wasm2c_demo_instantiate(&m);
  printf("sum %u at4 %u at99 %u\\n", w2c_demo_sum(&m), w2c_demo_at(&m, 4), w2c_demo_at(&m, 99));
#ifndef NO_PEEK
  wasm_rt_trap_t trap = wasm_rt_impl_try();
  if (trap == WASM_RT_TRAP_NONE) printf("peek %u\\n", w2c_demo_peek(&m, 0xFFFFFFF0u));
  else printf("trap: %s\\n", wasm_rt_strerror(trap));
#endif
  wasm2c_demo_free(&m);
  wasm_rt_free();
  return 0;
}
`

const WASM2C = Bun.which('wasm2c')
const CC = Bun.which('cc') ?? Bun.which('clang') ?? Bun.which('gcc')

describe.skipIf(!WASM2C || !CC || process.platform === 'win32')('lib with wasm2c and a C compiler', () => {
  for (const checks of CHECKS) {
    test(`--checks ${checks}: the library compiles, runs, and ${checks === 'none' ? 'checks no access' : 'traps out of bounds'}`, async () => {
      const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
      try {
        await writeFile(join(dir, 'demo.ents'), DEMO)
        await writeFile(join(dir, 'main.c'), MAIN)
        const out = join(dir, 'out')
        const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out, '--checks', checks])
        expect(lib.stderr.toString()).toContain(`checks ${checks}`)
        expect(lib.exitCode).toBe(0)

        const header = await readFile(join(out, 'wasm-rt.h'), 'utf8')
        for (const d of checksDefines(checks)) expect(header).toContain(`#define ${d}`)
        const c = await readFile(join(out, 'demo.c'), 'utf8')
        expect(c.includes('no check on loads and stores */')).toBe(checks === 'none')

        // The C files the command says to compile.
        const said = lib.stderr.toString().match(/Compile (.*) with the program/)
        expect(said).not.toBeNull()
        const runtime = (said as RegExpMatchArray)[1].split(' ').filter((f) => f !== 'demo.c')
        const exe = join(dir, 'demo')
        const flags = checks === 'none' ? ['-DNO_PEEK'] : []
        const build = Bun.spawnSync([CC as string, '-O1', ...flags, '-I', out, '-o', exe, join(dir, 'main.c'), join(out, 'demo.c'), ...runtime.map((f) => join(out, f)), '-lm'])
        expect(build.stderr.toString()).not.toContain('error')
        expect(build.exitCode).toBe(0)

        const run = Bun.spawnSync([exe])
        const lines = run.stdout.toString().trim().split('\n')
        expect(lines[0]).toBe('sum 31 at4 5 at99 0')
        if (checks !== 'none') expect(lines[1]).toBe('trap: Out-of-bounds access in linear memory or a table')
      } finally {
        await rm(dir, { recursive: true, force: true })
      }
    }, 60_000)
  }
})
