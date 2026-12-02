// `encantis lib`: the parts that need no wasm2c everywhere, and the whole
// command, compiled with a C compiler and run, where wasm2c and cc are
// installed (CI installs wabt on Linux).

import { describe, expect, test } from 'bun:test'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { CHECKS, checksDefines, LibError, libName, uncheckMemory } from './lib'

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

  test('none takes the check out of each load and store', () => {
    const c = [
      '#if WASM_RT_MEMCHECK_GUARD_PAGES',
      '#define MEMCHECK(mem, a, t)',
      '#else',
      '#define MEMCHECK(mem, a, t) RANGE_CHECK(mem, a, sizeof(t))',
      '#endif',
    ].join('\n')
    expect(uncheckMemory(c)).toContain('#define MEMCHECK(mem, a, t) /* encantis lib --checks none: not checked */')
    expect(uncheckMemory(c)).not.toContain('RANGE_CHECK(mem, a, sizeof(t))')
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
        expect(c.includes('not checked */')).toBe(checks === 'none')

        const runtime = ['wasm-rt-impl.c', 'wasm-rt-exceptions-impl.c'].filter((f) => Bun.file(join(out, f)).size > 0)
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
