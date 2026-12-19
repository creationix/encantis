// Source maps (--source-map): the code is the one without a map, and each
// instruction's byte offset is at the place of the source it comes from.

import { afterAll, beforeAll, describe, expect, test } from 'bun:test'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, posix, win32 } from 'node:path'
import { typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import { functionsOf, sections } from './instructions'
import { decodeMappings, type Mapped, sourceNames, withSourceMap } from './sourcemap'
import { type OptimizeMode, optimizeByPlan, watToWasm } from './wasm'

const CLI = join(import.meta.dir, 'cli.ts')
const MODES = [undefined, 'optimize', 'release'] as const

async function build(entry: string, mode: OptimizeMode | undefined, output: string, checkHost = false): Promise<{ plain: Uint8Array; mapped: Mapped }> {
  const { modules, errors } = await loadModule(entry)
  const { results: checked, errors: refused } = typecheckProgram(modules, entry, { includeTests: false })
  expect([...errors, ...refused].map((e) => e.message)).toEqual([])
  const wat = programToWat(modules, checked, entry, { checkHost })
  const unoptimized = await watToWasm(entry, wat)
  const { wasm, plan } = mode ? await optimizeByPlan(unoptimized, mode) : { wasm: unoptimized, plan: null }
  return { plain: wasm, mapped: await withSourceMap({ modules, checked, entry, checkHost, wat, unoptimized, wasm, plan }, output) }
}

// The place a map gives a byte offset: `file:line:column`, from 1
function placeAt(map: string, offset: number): string | null {
  const { sources, mappings } = JSON.parse(map) as { sources: string[]; mappings: string }
  const from = decodeMappings(mappings).filter((s) => s.column <= offset).at(-1)?.source
  return from ? `${decodeURIComponent(sources[from.index])}:${from.line + 1}:${from.column + 1}` : null
}

// Programs whose traps and calls are marked: `/*@x*/` is right before the
// place x. The text has characters outside ASCII, one of them of two UTF-16
// units, before places on their lines.
const MAIN = `// Ünïcödé 🐙
import "./lib/shapes" (
  "ratio" func ratio(a: i32, b: i32) -> i32
  "at" func at(comptime T: type, p: [*]T, i: u32) -> T
)
export memory 1

inline func halved(a: i32, by: i32) -> i32 {
  let twice = a + a
  return twice /*@inlined*// by
}

func inner(a: i32, b: i32) -> i32 {
  assert a > -100
  return (a + 1) /* 🐙 */ /*@inner*// b
}

export func divide(a: i32, b: i32) -> i32 => a /*@divide*// b
export func nested(a: i32, b: i32) -> i32 {
  let first = a * 3
  return first + /*@nested*/inner(first, b)
}
export func in_loop(n: i32) -> i32 {
  let sum = 0
  for i in 10 {
    sum += 100
      /*@in_loop*// (n - (i as i32))
  }
  return sum
}
export func branch(a: i32, b: i32) -> i32 {
  if a == 1 {
    return 5
  } elif a == 2 {
    return 7 /*@branch*/% b
  } else {
    /*@assert*/assert b == 9
  }
  return 1
}
export func inlined(a: i32, b: i32) -> i32 {
  let x = a * 7
  return x + halved(x, b)
}
export func load(p: u32) -> u32 => (p as *u32)./*@load*/*
export func store(p: u32, x: u64) {
  let q = p as *mut u64
  /*@store*/q.* = x
}
export func at8(p: u32, i: u32) -> u32 => /*@at8*/at(u8, p as [*]u8, i) as u32
export func at64(p: u32, i: u32) -> u64 => /*@at64*/at(u64, p as [*]u64, i)
export func other(a: i32, b: i32) -> i32 => 1 + /*@other*/ratio(a, b)
export func truncated(x: f64) -> i32 => x /*@truncated*/to i32
export func never(a: i32) -> i32 {
  if a == 3 { return 1 }
  /*@never*/unreachable
}
`
const SHAPES = `// another file
export func ratio(a: i32, b: i32) -> i32 {
  let t = a ^ 21
  return t /*@ratio*// b
}
export func at(comptime T: type, p: [*]T, i: u32) -> T {
  return p/*@at*/[i]
}
`

// Each call that traps, and the places of its stack, innermost first. A call
// that an optimized build puts in its caller has no frame of its own there.
const FAR = 0xfffffff0 | 0
const TRAPS: [name: string, args: (number | bigint)[], places: string[]][] = [
  ['divide', [1, 0], ['divide']],
  ['nested', [1, 0], ['inner', 'nested']],
  ['in_loop', [4], ['in_loop']],
  ['branch', [2, 0], ['branch']],
  ['branch', [3, 0], ['assert']],
  ['inlined', [1, 0], ['inlined']],
  ['load', [FAR], ['load']],
  ['store', [FAR, 1n], ['store']],
  ['at8', [FAR, 1], ['at', 'at8']],
  ['at64', [FAR, 1], ['at', 'at64']],
  ['other', [1, 0], ['ratio', 'other']],
  ['truncated', [1e300], ['truncated']],
  ['never', [1], ['never']],
]

// Calls each export of TRAPS in node, whose stack traces say the byte offset
// of each frame, which JavaScriptCore's don't.
const RUNNER = `
const { readFileSync } = require('node:fs')
const calls = JSON.parse(readFileSync(0, 'utf8'))
const { exports: program } = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(process.argv[2])))
console.log(JSON.stringify(calls.map(([name, args]) => {
  try {
    program[name](...args.map((a) => typeof a === 'string' ? BigInt(a) : a))
    return null
  } catch (e) {
    return [...e.stack.matchAll(/at (\\S+) \\(wasm:.*:0x([0-9a-f]+)\\)/g)].map((m) => [m[1], Number.parseInt(m[2], 16)])
  }
})))
`

let dir: string
let entry: string
const places = new Map<string, string>()
beforeAll(async () => {
  dir = await mkdtemp(join(tmpdir(), 'encantis-map-'))
  entry = join(dir, 'main.ents')
  await mkdir(join(dir, 'lib'))
  await writeFile(join(dir, 'runner.cjs'), RUNNER)
  for (const [file, text] of [['main.ents', MAIN], ['lib/shapes.ents', SHAPES]]) {
    await writeFile(join(dir, file), text)
    for (const [line, code] of text.split('\n').entries()) {
      for (const m of code.matchAll(/\/\*@(\w+)\*\//g)) places.set(m[1], `${file}:${line + 1}:${m.index + m[0].length + 1}`)
    }
  }
})
afterAll(() => rm(dir, { recursive: true }))

describe('source maps', () => {
  for (const mode of MODES) {
    test(`a trap's offset is at its place in the source: ${mode ?? 'debug'}`, async () => {
      const output = join(dir, `${mode}.wasm`)
      const { plain, mapped } = await build(entry, mode, output)
      await writeFile(output, mapped.wasm)
      expect(Buffer.compare(mapped.wasm.slice(0, plain.length), plain)).toBe(0)
      const run = Bun.spawnSync(['node', join(dir, 'runner.cjs'), output], {
        stdin: Buffer.from(JSON.stringify(TRAPS.map(([name, args]) => [name, args.map((a) => (typeof a === 'bigint' ? String(a) : a))]))),
      })
      expect(run.stderr.toString()).toBe('')
      const stacks = JSON.parse(run.stdout.toString()) as ([string, number][] | null)[]
      const got = stacks.map((stack, i) => [TRAPS[i][0], stack?.map(([, at]) => placeAt(mapped.map, at))])
      const want = TRAPS.map(([name, , at]) => [name, at.map((p) => places.get(p) ?? null)])
      if (!mode) {
        expect(got).toEqual(want)
        // The functions are called what the WAT calls them
        expect(stacks[1]?.map(([name]) => name)).toEqual(['inner', 'nested'])
        expect(stacks[10]?.map(([name]) => name)).toEqual(['shapes$ratio', 'other'])
      } else {
        // Inlined calls have no frame: the innermost place is the trap's
        expect(got.map(([name, at]) => [name, at?.[0]])).toEqual(want.map(([name, at]) => [name, at?.[0]]))
        for (const [i, [, at]] of got.entries()) expect(want[i][1]).toEqual(expect.arrayContaining(at as string[]))
      }
    }, 30_000)
  }

  test('every program here has a map of its code, which is as it is without one', async () => {
    const root = join(import.meta.dir, '../../..')
    const files = [...new Bun.Glob('{examples,lib}/**/*.ents').scanSync(root)].sort()
    for (const file of files) {
      for (const mode of [undefined, 'optimize'] as const) {
        const { plain, mapped } = await build(join(root, file), mode, join(root, 'out', 'a.wasm'))
        expect(mapped.partial).toEqual([])
        expect(Buffer.compare(mapped.wasm.slice(0, plain.length), plain)).toBe(0)
        expect(sections(mapped.wasm).slice(sections(plain).length).map((s) => s.id)).toEqual([0, 0])
        valid(mapped)
      }
    }
  }, 300_000)

  // Codegen reads the text it has written, where a mark must be in no way:
  // these are the shapes that once were not read alike
  test('marks change no code codegen writes by what it has written', async () => {
    const shapes = `export memory 1
export func put(q: *mut (a: i8, b: i16, c: i32), v: i64) { q.* = (v to i8, v to i16, v to i32) }
export func addr(c: bool, ys: []u32, zs: []u32) -> bool {
  let xs = ys
  let p = &xs[if c { xs = either(c, ys, zs)  1 } else { 0 }]
  return p != none
}
func either(c: bool, a: []u32, b: []u32) -> []u32 => if c { a } else { b }
export func strip(x: u64) -> u64 => x >> ctz(x)
export func dropped(p: *mut u32, i: u32) { let _ = clz(next(p) + i) }
func next(p: *mut u32) -> u32 { p.* += 1  return p.* }
`
    const file = join(dir, 'shapes.ents')
    await writeFile(file, shapes)
    expect((await build(file, undefined, join(dir, 'shapes.wasm'))).mapped.partial).toEqual([])
  })

  test('a checked host boundary is at the declaration it is of', async () => {
    const file = join(dir, 'host.ents')
    await writeFile(file, 'import "e" "f" func f() -> u8\nexport func g(x: u8) -> u8 => x\nexport func h() -> u8 => f()\n')
    const { mapped } = await build(file, undefined, join(dir, 'host.wasm'), true)
    const traps = functionsOf(mapped.wasm).map((f) => f.instructions.filter((i) => i.opcode === 0).map((i) => placeAt(mapped.map, i.at)))
    expect(traps.filter((t) => t.length > 0)).toEqual([['host.ents:1:12'], ['host.ents:2:8']])
  })

  test('sources are named from the map, with no folder of the build machine', () => {
    const names = (path: typeof posix, output: string, ...sources: string[]) => sourceNames(sources, output, path)
    expect(names(posix, '/home/me/app/out/a.wasm', '/home/me/app/src/a b#.ents', '/home/me/lib/é.ents')).toEqual(['../src/a%20b%23.ents', '../../lib/%C3%A9.ents'])
    expect(names(posix, '/tmp/a.wasm', '/home/me/app/a.ents', '/home/me/app/lib/b.ents')).toEqual(['a.ents', 'lib/b.ents'])
    expect(names(win32, 'C:\\app\\out\\a.wasm', 'C:\\app\\src\\a.ents')).toEqual(['../src/a.ents'])
    expect(names(win32, 'D:\\out\\a.wasm', 'C:\\app\\src\\a.ents', 'C:\\app\\lib\\b.ents')).toEqual(['src/a.ents', 'lib/b.ents'])
  })

  test('on the command line', async () => {
    const run = (...args: string[]) => {
      const { exitCode, stderr } = Bun.spawnSync([process.execPath, CLI, ...args], { cwd: dir })
      return { exitCode, stderr: stderr.toString() }
    }
    expect(run('wasm', 'main.ents', '--source-map').exitCode).toBe(0)
    const map = await Bun.file(join(dir, 'main.wasm.map')).text()
    const wasm = Buffer.from(await Bun.file(join(dir, 'main.wasm')).arrayBuffer())
    expect(JSON.parse(map).sources.sort()).toEqual(['lib/shapes.ents', 'main.ents'])
    expect(JSON.parse(map).sourcesContent.sort()).toEqual([SHAPES, MAIN].sort())
    for (const file of [map, wasm]) expect(file.includes(dir)).toBe(false)
    expect(wasm.subarray(-13).toString()).toBe('main.wasm.map')
    for (const [args, why] of [
      [['wasm', 'main.ents', '-o', '-'], 'give -o a file, not stdout'],
      [['wasm', 'main.ents', '--size'], '--size without -o writes no module'],
      [['compile', 'main.ents'], '--source-map is for wasm'],
      [['lib', 'main.ents'], '--source-map is for wasm'],
    ] as const) {
      const { exitCode, stderr } = run(...args, '--source-map')
      expect(stderr).toStartWith('Error: ')
      expect(stderr).toContain(why)
      expect(exitCode).toBe(1)
    }
  }, 30_000)
})

// A map whose offsets rise and are instructions' or functions' own, and whose
// places are all in their sources
function valid({ wasm, map }: Mapped): void {
  const { version, sources, sourcesContent, mappings } = JSON.parse(map) as { version: number; sources: string[]; sourcesContent: string[]; mappings: string }
  expect(version).toBe(3)
  expect(sources.filter((s) => s.startsWith('/') || s.includes('\\'))).toEqual([])
  const lines = sourcesContent.map((text) => text.split('\n'))
  const starts = new Set(functionsOf(wasm).flatMap((f) => [f.start, ...f.instructions.map((i) => i.at)]))
  let last = -1
  const wrong = decodeMappings(mappings).filter(({ column, source }) => {
    const rises = column > last
    last = column
    const inside = !source || (source.column >= 0 && source.column < (lines[source.index]?.[source.line]?.length ?? -1))
    return !rises || !starts.has(column) || !inside
  })
  expect(wrong).toEqual([])
}
