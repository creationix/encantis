// `encantis lib`: the parts that need no wasm2c everywhere, and the whole
// command, compiled with a C compiler and run, where wasm2c and cc are
// installed (CI installs wabt on Linux).

import { describe, expect, test } from 'bun:test'
import { chmod, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { CHECKS, type Checks, checksDefines, ffiExports, ffiFiles, findWasm2c, LibError, libName, sources, uncheckMemory } from './lib'
import { programToWat, type HostItem } from '@encantis/compiler/codegen'
import { typecheckProgram } from '@encantis/compiler/checker'
import { loadFiles } from '@encantis/compiler/test-utils'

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

  test('--debug is for lib, and does not go with an optimizing flag', () => {
    const lib = Bun.spawnSync([process.execPath, CLI, 'lib', 'x.ents', '--debug', '--release'])
    expect(lib.exitCode).toBe(1)
    expect(lib.stderr.toString()).toContain('--debug translates the unoptimized module')
    const wasm = Bun.spawnSync([process.execPath, CLI, 'wasm', 'x.ents', '--debug'])
    expect(wasm.exitCode).toBe(1)
    expect(wasm.stderr.toString()).toContain('--debug is for lib')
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

  // As in a bun run script of a project with the npm package wabt: its
  // wasm2c, without the runtime, is first on PATH.
  test('a wasm2c on PATH without its runtime is passed over for one with it', async () => {
    const npm = await mkdtemp(join(tmpdir(), 'encantis-npm-wabt-'))
    const { prefix, bin } = await install(true)
    const { PATH, WASM2C } = process.env
    try {
      await writeFile(join(npm, 'wasm2c'), '#!/bin/sh\necho 1.0.37\n')
      await chmod(join(npm, 'wasm2c'), 0o755)
      delete process.env.WASM2C
      process.env.PATH = [npm, join(prefix, 'bin'), PATH].join(':')
      expect(findWasm2c().bin).toBe(bin)
      // With no whole one, the error is the first one's.
      process.env.PATH = npm
      expect(() => findWasm2c()).toThrow(`wasm2c's runtime file wasm-rt.h was not found beside ${await realpath(join(npm, 'wasm2c'))}`)
    } finally {
      process.env.PATH = PATH
      if (WASM2C !== undefined) process.env.WASM2C = WASM2C
      await rm(npm, { recursive: true, force: true })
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
const DEMO = `export memory

data table = [3:u32, 1, 4, 1, 5, 9, 2, 6]

export func sum() -> u32 {
  let t: u32 = 0
  for x in table { t += x }
  return t
}

export func at(i: u32) -> u32 => table[i] ?? 0

export func peek(p: u32) -> u32 => (p as *u32).*

data counter = mut [0:u32; 1]

export func bump() { counter[0] += 1 }

export func counter_at() -> u32 => counter as u32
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
  // Each way of checking the release build, and the unoptimized module (--debug)
  const builds: [Checks, string[]][] = [...CHECKS.map((c): [Checks, string[]] => [c, []]), ['bounds', ['--debug']]]
  for (const [checks, debug] of builds) {
    test(`--checks ${checks}${debug.map((f) => ` ${f}`).join('')}: the library compiles, runs, and ${checks === 'none' ? 'checks no access' : 'traps out of bounds'}`, async () => {
      const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
      try {
        await writeFile(join(dir, 'demo.ents'), DEMO)
        await writeFile(join(dir, 'main.c'), MAIN)
        const out = join(dir, 'out')
        const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out, '--checks', checks, ...debug])
        expect(lib.stderr.toString()).toContain(`checks ${checks}`)
        expect(lib.stderr.toString().includes('Optimized for release')).toBe(debug.length === 0)
        expect(lib.exitCode).toBe(0)
        const readme = await readFile(join(out, 'README.md'), 'utf8')
        expect(readme).toContain(debug.length === 0 ? 'its release wasm module' : 'its unoptimized wasm module')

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
        // With guard pages, macOS cannot tell the two apart: ", or call stack exhausted"
        if (checks !== 'none') expect(lines[1]).toStartWith('trap: Out-of-bounds access in linear memory or a table')
      } finally {
        await rm(dir, { recursive: true, force: true })
      }
    }, 60_000)
  }
})

// The FFI layer is written from wasm2c's header: what it wraps and what it
// leaves out.
describe('the FFI layer', () => {
  const HEADER = `void wasm2c_demo_instantiate(w2c_demo*);
wasm_rt_memory_t* w2c_demo_memory(w2c_demo* instance);
u32 w2c_demo_sum(w2c_demo*);
f64 w2c_demo_scale(w2c_demo*, f64, u32);
void w2c_demo_reset(w2c_demo*);
wasm_rt_externref_t w2c_demo_canvas(w2c_demo*);
void w2c_demo_draw(w2c_demo*, wasm_rt_externref_t, u32);
u32 w2c_demo_long0x2Dname(w2c_demo*, u64);
`

  test('numbers in and out are wrapped; a host reference is left out and named', () => {
    const { exports, memory, imports, skipped } = ffiExports('demo', HEADER)
    expect(exports).toEqual([
      { c: 'sum', result: 'u32', params: [] },
      { c: 'scale', result: 'f64', params: ['f64', 'u32'] },
      { c: 'reset', result: 'void', params: [] },
      { c: 'long0x2Dname', result: 'u32', params: ['u64'] },
    ])
    expect(memory).toBe('memory')
    expect(imports).toBe(false)
    expect(skipped).toEqual(['canvas', 'draw'])
    const files = ffiFiles('demo', HEADER)
    expect(files?.h).toContain('DEMO_FFI_API double demo_scale(demo_ffi* p, double a0, uint32_t a1);')
    expect(files?.h).toContain('result): canvas, draw.')
    expect(files?.c).toContain('if (p->trap == WASM_RT_TRAP_NONE) r = w2c_demo_scale(&p->m, a0, a1);')
  })

  test('a brand of a number is a C type of its name, which nothing checks (reference 2.13)', async () => {
    const source = `type RopeId = brand u32
type Ids = brand []u32
export func rope_len(id: RopeId, n: u32) -> RopeId => id
export func first(ids: Ids) -> u32 => ids.len
`
    const { load, path } = await loadFiles({ 'main.ents': source }, { includeTests: false })
    const { results } = typecheckProgram(load.modules, path)
    const hosts: HostItem[] = []
    programToWat(load.modules, results, path, { hosts })
    const header = `void wasm2c_demo_instantiate(w2c_demo*);
u32 w2c_demo_rope_len(w2c_demo*, u32, u32);
u32 w2c_demo_first(w2c_demo*, u32, u32);
`
    const files = ffiFiles('demo', header, true, hosts)
    expect(files?.h).toContain('typedef uint32_t demo_RopeId;')
    expect(files?.h).toContain('DEMO_FFI_API demo_RopeId demo_rope_len(demo_ffi* p, demo_RopeId a0, uint32_t a1);')
    // (a brand of a slice is two numbers: no one C type names it)
    expect(files?.h).toContain('DEMO_FFI_API uint32_t demo_first(demo_ffi* p, uint32_t a0, uint32_t a1);')
    expect(files?.c).toContain('demo_RopeId demo_rope_len(demo_ffi* p, demo_RopeId a0, uint32_t a1)')
  })

  test('each brand of the program is one C type, by its name where it is declared, with its module where two share a name', async () => {
    const { load, path } = await loadFiles({
      'main.ents': `import "./ropes" (
  "RopeId" type Rope = brand u32
  "new_rope" func new_rope() -> Rope
)
import "./cells" "CellId" type CellId = brand u32
import "./cells" "RopeId" type CellRope = brand u32
export func make() -> Rope => new_rope()
export func keep(r: Rope, c: CellId) -> Rope => r
export func cell(r: CellRope) -> CellRope => r
`,
      'ropes.ents': 'export type RopeId = brand u32\nexport func new_rope() -> RopeId => 7\n',
      'cells.ents': 'export type RopeId = brand u32\nexport type CellId = brand u32\n',
    }, { includeTests: false })
    const { results, errors } = typecheckProgram(load.modules, path)
    expect(errors).toEqual([])
    const hosts: HostItem[] = []
    programToWat(load.modules, results, path, { hosts })
    const header = `void wasm2c_demo_instantiate(w2c_demo*);
u32 w2c_demo_make(w2c_demo*);
u32 w2c_demo_keep(w2c_demo*, u32, u32);
u32 w2c_demo_cell(w2c_demo*, u32);
`
    const h = ffiFiles('demo', header, true, hosts)?.h ?? ''
    expect(h.match(/typedef uint32_t .*;/g)).toEqual(['typedef uint32_t demo_ropes_RopeId;', 'typedef uint32_t demo_CellId;', 'typedef uint32_t demo_cells_RopeId;'])
    expect(h).toContain('DEMO_FFI_API demo_ropes_RopeId demo_make(demo_ffi* p);')
    expect(h).toContain('DEMO_FFI_API demo_ropes_RopeId demo_keep(demo_ffi* p, demo_ropes_RopeId a0, demo_CellId a1);')
    expect(h).toContain('DEMO_FFI_API demo_cells_RopeId demo_cell(demo_ffi* p, demo_cells_RopeId a0);')
  })

  test("a wabt without wasm_rt_init_thread is set up on the first thread only", () => {
    const files = ffiFiles('demo', HEADER, false)
    expect(files?.c).not.toContain('wasm_rt_init_thread')
    expect(files?.h).toContain('only that one may')
    expect(ffiFiles('demo', HEADER)?.c).toContain('wasm_rt_init_thread();')
  })

  test('an instance that traps while starting frees each memory and table it allocated', () => {
    const header = `typedef struct w2c_demo {\n  wasm_rt_funcref_table_t w2c_T0;\n  wasm_rt_memory_t w2c_M0;\n  u32 w2c_g0;\n} w2c_demo;\n\n${HEADER}`
    expect(ffiExports('demo', header).held).toEqual([
      { field: 'w2c_T0', free: 'wasm_rt_free_funcref_table' },
      { field: 'w2c_M0', free: 'wasm_rt_free_memory' },
    ])
    const c = ffiFiles('demo', header)?.c
    expect(c).toContain('  if (m->w2c_T0.data) wasm_rt_free_funcref_table(&m->w2c_T0);\n  if (m->w2c_M0.data) wasm_rt_free_memory(&m->w2c_M0);\n}')
    expect(c).toContain('free_started(&p->m);\n    free(p);\n    return NULL;')
  })

  test('a module that takes imports has no FFI layer', () => {
    expect(ffiFiles('demo', 'void wasm2c_demo_instantiate(w2c_demo*, struct w2c_host*);\nu32 w2c_demo_sum(w2c_demo*);\n')).toBeNull()
  })

  test('an export named like a function of the layer, or like its instance type, is an error', () => {
    expect(() => ffiFiles('demo', 'void wasm2c_demo_instantiate(w2c_demo*);\nu32 w2c_demo_ffi_new(w2c_demo*);\n')).toThrow(LibError)
    expect(() => ffiFiles('demo', 'void wasm2c_demo_instantiate(w2c_demo*);\nu32 w2c_demo_ffi_thread_end(w2c_demo*);\n')).toThrow(LibError)
    // demo_ffi is the instance's type
    expect(() => ffiFiles('demo', 'void wasm2c_demo_instantiate(w2c_demo*);\nu32 w2c_demo_ffi(w2c_demo*);\n')).toThrow(LibError)
  })

  test("wasm2c's own C name of the module is read from the header (my_lib is w2c_my__lib)", () => {
    const header = 'void wasm2c_my__lib_instantiate(w2c_my__lib*);\nwasm_rt_memory_t* w2c_my__lib_memory(w2c_my__lib* instance);\nu32 w2c_my__lib_one(w2c_my__lib*, u32);\n'
    const { prefix, exports, memory } = ffiExports('my_lib', header)
    expect(prefix).toBe('my__lib')
    expect(exports).toEqual([{ c: 'one', result: 'u32', params: ['u32'] }])
    expect(memory).toBe('memory')
    const files = ffiFiles('my_lib', header)
    expect(files?.h).toContain('MY_LIB_FFI_API uint32_t my_lib_one(my_lib_ffi* p, uint32_t a0);')
    expect(files?.c).toContain('w2c_my__lib m;')
    expect(files?.c).toContain('r = w2c_my__lib_one(&p->m, a0);')
    expect(files?.c).not.toContain('w2c_my_lib')
  })

  test('an export of more than one result (a struct wasm_multi_...) is left out and named', () => {
    const header = 'void wasm2c_demo_instantiate(w2c_demo*);\nstruct wasm_multi_id w2c_demo_two(w2c_demo*, u32);\nu32 w2c_demo_one(w2c_demo*);\n'
    const { exports, skipped } = ffiExports('demo', header)
    expect(exports.map((e) => e.c)).toEqual(['one'])
    expect(skipped).toEqual(['two'])
  })

  test('a thread frees what the runtime set up for it with <name>_ffi_thread_end', () => {
    expect(ffiFiles('demo', HEADER)?.h).toContain('DEMO_FFI_API void demo_ffi_thread_end(void);')
    expect(ffiFiles('demo', HEADER)?.c).toContain('wasm_rt_free_thread();')
    expect(ffiFiles('demo', HEADER, false)?.c).not.toContain('wasm_rt_free_thread')
  })
})

// The FFI layer run: a trap stays with the instance, so a call after it
// returns 0 without running; a new instance, on another thread too, goes on.
const FFI_MAIN = `#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include "demo-ffi.h"

static void* other(void* p) {
  printf("thread sum %u\\n", demo_sum((demo_ffi*)p));
  demo_ffi_thread_end();
  return NULL;
}

int main(void) {
  demo_ffi* p = demo_ffi_new();
  /* one call a statement: C does not say in which order arguments are evaluated */
  uint32_t sum = demo_sum(p);
  uint32_t at4 = demo_at(p, 4);
  demo_bump(p);
  uint32_t at = demo_counter_at(p);
  printf("sum %u at4 %u trap %d\\n", sum, at4, demo_ffi_trap(p));
  uint32_t v = demo_peek(p, 0xFFFFFFF0u);
  int32_t trap = demo_ffi_trap(p);
  printf("peek %u trap %s\\n", v, trap ? demo_ffi_trap_text(trap) : "none");
  at4 = demo_at(p, 4);
  demo_bump(p);
  uint32_t counter;
  memcpy(&counter, demo_ffi_memory(p) + at, sizeof counter);
  printf("after at4 %u trap kept %d counter %u\\n", at4, trap != 0 && demo_ffi_trap(p) == trap, counter);
  demo_ffi_delete(p);
  p = demo_ffi_new();
  at4 = demo_at(p, 4);
  printf("new at4 %u trap %d\\n", at4, demo_ffi_trap(p));
#ifndef NO_THREAD
  pthread_t t;
  pthread_create(&t, NULL, other, p);
  pthread_join(t, NULL);
#endif
  demo_ffi_delete(p);
  return 0;
}
`

describe.skipIf(!WASM2C)('the FFI layer with wasm2c', () => {
  // What the host and the program keep in range, as lib writes it for a
  // compiled program (reference 7.2)
  const RANGED = `type Size = (w: u32#100, h: u32#100)
enum Shape { Dot, Circle(r: u8#16) }
export "q\\"x" func area(s: Size) -> u32 => s.w * s.h
export "é" func first(xs: []u32#6) -> u32 => xs[0] ?? 0
export func radius(s: Shape) -> u32 => if let Circle(r) = s { r } else { 0 }
export func clamp(i: u32) -> u32#6 => if i < 6 { i as u32#6 } else { 5 }
export func split(n: u32#36) -> (u32#6, u32#6) => ((n / 6) as u32#6, (n % 6) as u32#6)
export global level: u32#4 = 0
export func plain(i: u32) -> u32 => i
export "a-b" func f1(i: u32#3) -> u32 => i
`

  test('the ranges are written in the README and the FFI header, with who keeps each and where it crosses', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
    try {
      const out = join(dir, 'out')
      await writeFile(join(dir, 'demo.ents'), RANGED)
      const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out])
      expect(lib.exitCode).toBe(0)
      const h = await readFile(join(out, 'demo-ffi.h'), 'utf8')
      // Each export by its C function, with its own name beside it where
      // that differs (wasm2c's C names differ by version); each argument as
      // the C signature has it; who keeps each range
      expect(h).toMatch(/ \* {3}demo_\w+ \(export "q"x"\): a0 \(s\.w\) in 0\.\.99 \(u32#100\), kept by the caller\n \* {3}demo_\w+ \(export "q"x"\): a1 \(s\.h\) in 0\.\.99 \(u32#100\), kept by the caller\n \* {3}demo_\w+ \(export "é"\): memory at a0 \(xs\[\*\]\) in 0\.\.5 \(u32#6\), kept by both\n/)
      expect(h).toContain(` *   demo_radius: a1 (s.Circle.r) in 0..15 (u8#16), kept by the caller
 *   demo_clamp: result in 0..5 (u32#6), kept by the program
`)
      expect(h).toMatch(/ \* {3}demo_\w+ \(export "a-b"\): a0 \(i\) in 0\.\.2 \(u32#3\), kept by the caller\n \*\/\n/)
      expect(h).not.toContain(' *   a-b:')
      // What the FFI leaves out (more than one result, a global) has no range there
      expect(h).toContain('result): split, level.')
      expect(h).not.toContain('u32#36')
      expect(h).not.toContain('u32#4')
      expect(h).not.toContain('plain:')
      const readme = await readFile(join(out, 'README.md'), 'utf8')
      expect(readme).toContain(`| Export or import | Value | Where | Range | Kept by |
|---|---|---|---|---|
| export \`q"x\` | \`s.w\` | argument 0 | 0..99 (\`u32#100\`) | the host |
| export \`q"x\` | \`s.h\` | argument 1 | 0..99 (\`u32#100\`) | the host |
| export \`é\` | \`xs[*]\` | memory at argument 0 | 0..5 (\`u32#6\`) | both |
| export \`radius\` | \`s.Circle.r\` | argument 1 | 0..15 (\`u8#16\`) | the host |
| export \`clamp\` | \`result\` | result | 0..5 (\`u32#6\`) | the program |
| export \`split\` | \`n\` | argument 0 | 0..35 (\`u32#36\`) | the host |
| export \`split\` | \`result.0\` | result 0 | 0..5 (\`u32#6\`) | the program |
| export \`split\` | \`result.1\` | result 1 | 0..5 (\`u32#6\`) | the program |
| export global \`level\` | \`level\` | global level | 0..3 (\`u32#4\`) | both |
`)
      expect(readme).toContain('given 7 returns 7')
      expect(readme).not.toContain('always in its range')
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  }, 60_000)

  // Built with --check-host, the README and the header say which ranges the
  // program checks: the host's in an argument or a result, not a global's
  // or memory's; and the command recorded has the flag
  test('lib --check-host says what it checks', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
    try {
      const out = join(dir, 'out')
      await writeFile(join(dir, 'demo.ents'), RANGED)
      const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out, '--check-host'])
      expect(lib.exitCode).toBe(0)
      const h = await readFile(join(out, 'demo-ffi.h'), 'utf8')
      expect(h).toContain('the program checks each argument (built with --check-host)')
      expect(h).not.toContain('nothing checks it')
      expect(h).toContain(` *   demo_radius: a1 (s.Circle.r) in 0..15 (u8#16), kept by the caller, checked
 *   demo_clamp: result in 0..5 (u32#6), kept by the program
`)
      expect(h).toMatch(/memory at a0 \(xs\[\*\]\) in 0\.\.5 \(u32#6\), kept by both\n/)
      const readme = await readFile(join(out, 'README.md'), 'utf8')
      expect(readme).toContain('Written by `encantis lib --checks auto --check-host`')
      expect(readme).not.toContain('nothing checks it')
      expect(readme).toContain(`| export \`q"x\` | \`s.w\` | argument 0 | 0..99 (\`u32#100\`) | the host, checked |
| export \`q"x\` | \`s.h\` | argument 1 | 0..99 (\`u32#100\`) | the host, checked |
| export \`é\` | \`xs[*]\` | memory at argument 0 | 0..5 (\`u32#6\`) | both |
`)
      expect(readme).toContain('| export global \`level\` | \`level\` | global level | 0..3 (\`u32#4\`) | both |\n')
      expect(readme).toContain('given 7 traps where 7 comes in')
      expect(readme).not.toContain('given 7 returns 7')
      const c = await readFile(join(out, 'wasm-rt.h'), 'utf8')
      expect(c).toContain('`encantis lib --checks auto --check-host`')
      // With no range in the program, the header still says the flag
      const plain = join(dir, 'plain')
      await writeFile(join(dir, 'u8.ents'), 'export func f(x: u8) -> u8 => x\n')
      expect(Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'u8.ents'), '-o', plain, '--check-host']).exitCode).toBe(0)
      expect(await readFile(join(plain, 'u8-ffi.h'), 'utf8')).toContain('Written by encantis lib --check-host:')
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  }, 60_000)

  test('a module with imports, which has no FFI layer, lists their ranges in the README', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
    try {
      const out = join(dir, 'out')
      await writeFile(join(dir, 'demo.ents'), `import "env" (
  "roll" func roll(sides: u32#7) -> u32#6
  "seed" global seed: u32#9
)
export func go() -> u32 => roll(6) + seed
`)
      const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out])
      expect(lib.exitCode).toBe(0)
      expect(await Bun.file(join(out, 'demo-ffi.h')).exists()).toBe(false)
      expect(await readFile(join(out, 'README.md'), 'utf8')).toContain(`| import \`roll\` from \`env\` | \`sides\` | argument 0 | 0..6 (\`u32#7\`) | the program |
| import \`roll\` from \`env\` | \`result\` | result | 0..5 (\`u32#6\`) | the host |
| import global \`seed\` from \`env\` | \`seed\` | global seed | 0..8 (\`u32#9\`) | the host |
`)
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  }, 60_000)

  test('a program with no ranges has no section on them', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
    try {
      const out = join(dir, 'out')
      await writeFile(join(dir, 'demo.ents'), DEMO)
      expect(Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out]).exitCode).toBe(0)
      expect(await readFile(join(out, 'README.md'), 'utf8')).not.toContain('## Ranges')
      expect(await readFile(join(out, 'demo-ffi.h'), 'utf8')).not.toContain('Ranges')
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  }, 60_000)

  test('written again for a module that now takes imports, the old FFI files are removed', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
    try {
      const out = join(dir, 'out')
      const lib = () => Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out])
      await writeFile(join(dir, 'demo.ents'), DEMO)
      expect(lib().exitCode).toBe(0)
      expect(await Bun.file(join(out, 'demo-ffi.c')).exists()).toBe(true)
      await writeFile(join(dir, 'demo.ents'), `import "env" (\n  "tick" func tick(n:u32) -> u32\n)\n${DEMO}export func ticked(n:u32) -> u32 => tick(n)\n`)
      const again = lib()
      expect(again.exitCode).toBe(0)
      expect(again.stderr.toString()).not.toContain('demo-ffi.c')
      expect(await Bun.file(join(out, 'demo-ffi.c')).exists()).toBe(false)
      expect(await Bun.file(join(out, 'demo-ffi.h')).exists()).toBe(false)
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  }, 60_000)
})

describe.skipIf(!WASM2C || !CC || process.platform === 'win32')('the FFI layer with wasm2c and a C compiler', () => {
  for (const checks of ['bounds', 'guard'] as const) {
    test(`--checks ${checks}: a trap stays with the instance, and a new one goes on, on another thread too`, async () => {
      const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
      try {
        await writeFile(join(dir, 'demo.ents'), DEMO)
        await writeFile(join(dir, 'main.c'), FFI_MAIN)
        const out = join(dir, 'out')
        const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out, '--checks', checks])
        expect(lib.exitCode).toBe(0)
        const said = (lib.stderr.toString().match(/Compile (.*) with the program/) as RegExpMatchArray)[1].split(' ')
        expect(said).toContain('demo-ffi.c')
        const exe = join(dir, 'demo')
        // A wabt before 1.0.35 sets up the first thread only
        const threads = (await readFile(join(out, 'wasm-rt.h'), 'utf8')).includes('wasm_rt_init_thread')
        const flags = threads ? [] : ['-DNO_THREAD']
        const build = Bun.spawnSync([CC as string, '-O1', ...flags, '-I', out, '-o', exe, join(dir, 'main.c'), ...said.map((f) => join(out, f)), '-lm', '-lpthread'])
        expect(build.stderr.toString()).not.toContain('error')
        expect(build.exitCode).toBe(0)
        const run = Bun.spawnSync([exe])
        // With guard pages, macOS cannot tell the two apart: ", or call stack exhausted"
        expect(run.stdout.toString().replace(', or call stack exhausted', '')).toBe(
          `sum 31 at4 5 trap 0\npeek 0 trap Out-of-bounds access in linear memory or a table\nafter at4 0 trap kept 1 counter 1\nnew at4 5 trap 0\n${threads ? 'thread sum 31\n' : ''}`,
        )
      } finally {
        await rm(dir, { recursive: true, force: true })
      }
    }, 60_000)
  }

  // A module whose instantiation traps: its data does not fit its memory.
  // The compiler refuses a memory too small for the data (`memory 0` here),
  // so the test builds one page and then has wasm2c's C allocate none.
  // demo_ffi_new() gives NULL each time and keeps nothing it allocated: the
  // library is compiled with malloc, calloc, realloc, free, mmap and munmap
  // renamed to functions of the test that count them.
  const TRAPS = 'memory 1\ndata bytes = [1:u8]\nexport func get() -> u8 => bytes[0]\n'
  const NO_PAGES = async (out: string) => {
    const c = join(out, 'demo.c')
    const source = await readFile(c, 'utf8')
    const shrunk = source.replace(/(wasm_rt_allocate_memory\(&instance->\w+, )1,/, '$10,')
    expect(shrunk).not.toBe(source)
    await writeFile(c, shrunk)
  }
  const COUNTED = ['malloc', 'calloc', 'realloc', 'free', 'mmap', 'munmap']
  const COUNT_MAIN = `#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include "demo-ffi.h"

static long blocks, maps;
void* counted_malloc(size_t n) { void* p = malloc(n); if (p) blocks++; return p; }
void* counted_calloc(size_t n, size_t s) { void* p = calloc(n, s); if (p) blocks++; return p; }
void* counted_realloc(void* q, size_t n) { void* p = realloc(q, n); if (p && !q) blocks++; return p; }
void counted_free(void* p) { if (p) blocks--; free(p); }
void* counted_mmap(void* a, size_t n, int prot, int flags, int fd, off_t o) {
  void* p = mmap(a, n, prot, flags, fd, o);
  if (p != MAP_FAILED) maps++;
  return p;
}
int counted_munmap(void* a, size_t n) { int r = munmap(a, n); if (r == 0) maps--; return r; }

int main(void) {
  demo_ffi* p = demo_ffi_new(); /* the first call sets up the runtime too */
  long b = blocks, m = maps;
  int made = p != NULL;
  for (int i = 0; i < 3; i++) made += demo_ffi_new() != NULL;
  printf("made %d, kept %ld blocks and %ld maps\\n", made, blocks - b, maps - m);
  return 0;
}
`
  for (const checks of ['bounds', 'guard'] as const) {
    test(`--checks ${checks}: an instance that traps while starting is freed`, async () => {
      const dir = await mkdtemp(join(tmpdir(), 'encantis-lib-'))
      try {
        await writeFile(join(dir, 'demo.ents'), TRAPS)
        await writeFile(join(dir, 'main.c'), COUNT_MAIN)
        const out = join(dir, 'out')
        const lib = Bun.spawnSync([process.execPath, CLI, 'lib', join(dir, 'demo.ents'), '-o', out, '--checks', checks])
        expect(lib.exitCode).toBe(0)
        await NO_PAGES(out)
        const said = (lib.stderr.toString().match(/Compile (.*) with the program/) as RegExpMatchArray)[1].split(' ')
        const objects: string[] = []
        for (const f of said) {
          const o = join(dir, `${f}.o`)
          const cc = Bun.spawnSync([CC as string, '-O1', '-c', ...COUNTED.map((c) => `-D${c}=counted_${c}`), '-o', o, join(out, f)])
          expect(cc.stderr.toString()).not.toContain('error')
          expect(cc.exitCode).toBe(0)
          objects.push(o)
        }
        const exe = join(dir, 'demo')
        const build = Bun.spawnSync([CC as string, '-O1', '-I', out, '-o', exe, join(dir, 'main.c'), ...objects, '-lm', '-lpthread'])
        expect(build.stderr.toString()).not.toContain('error')
        expect(build.exitCode).toBe(0)
        expect(Bun.spawnSync([exe]).stdout.toString()).toBe('made 0, kept 0 blocks and 0 maps\n')
      } finally {
        await rm(dir, { recursive: true, force: true })
      }
    }, 60_000)
  }
})
