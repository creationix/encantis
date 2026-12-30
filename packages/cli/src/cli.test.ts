// What the command line itself adds to a check error: where it is printed,
// and the calls an error inside an instance of a generic was required from.
// What the checker reports is tested in the compiler package.

import { describe, expect, test } from 'bun:test'
import { existsSync, readFileSync } from 'node:fs'
import { mkdir, mkdtemp, readFile, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { watOfSource } from '@encantis/compiler/test-utils'
import { optimizeWasm, watToWasm } from './wasm'

const CLI = join(import.meta.dir, 'cli.ts')

// `third` is instantiated for an array of two, which has no index 2: one
// error, inside the instance, with the call in `f` as the place it was
// required from.
const SHAPES = `data two = [1:u32, 2]
func third(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]

export func f() -> u32 => third(two)
`

// Runs `encantis <command> <file> [flags]` on SHAPES written to a file.
async function encantis(command: string, ...flags: string[]) {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
  try {
    const file = join(dir, 'shapes.ents')
    await writeFile(file, SHAPES)
    const run = Bun.spawnSync([process.execPath, CLI, command, file, ...flags])
    return { file, exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString() }
  } finally {
    await rm(dir, { recursive: true })
  }
}

describe('check --unchecked', () => {
  test('lists what nothing checks, and exits 0', async () => {
    // (the paths printed are from the real folder, and macOS's is behind a link)
    const dir = await realpath(await mkdtemp(join(tmpdir(), 'encantis-cli-')))
    try {
      const file = join(dir, 'a.ents')
      await writeFile(file, 'export memory\nexport func f(p: [*]u32, i: u32) -> u32 {\n  return p[i]\n}\n')
      const run = (...flags: string[]) => Bun.spawnSync([process.execPath, CLI, ...flags], { cwd: dir })
      const plain = run('check', file, '--unchecked')
      expect(plain.stdout.toString()).toBe('a.ents:3:12: index of a many-pointer: return p[i]\n1 unchecked place in 1 file\n')
      expect(plain.exitCode).toBe(0)
      expect(JSON.parse(run('check', file, '--unchecked', '--json').stdout.toString())).toEqual([{ file, line: 3, col: 12, what: 'index of a many-pointer', text: 'return p[i]' }])
      expect(run('wasm', file, '--unchecked').stderr.toString()).toBe('Error: --unchecked is for check\n')
    } finally {
      await rm(dir, { recursive: true })
    }
  })
})

describe('what a build writes beside its source', () => {
  // (#886: a name without .ents was the output's name too)
  test('a source whose name has no .ents is not written over', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const source = 'export func f() -> u32 => 1\n'
      await writeFile(join(dir, 'prog'), source)
      await writeFile(join(dir, 'named.ents'), source)
      const run = (...flags: string[]) => Bun.spawnSync([process.execPath, CLI, ...flags], { cwd: dir })
      expect(run('wasm', 'prog').stderr.toString()).toBe('Wrote 34 bytes to prog.wasm\n')
      expect(await readFile(join(dir, 'prog'), 'utf8')).toBe(source)
      expect((await readFile(join(dir, 'prog.wasm'))).subarray(0, 4).toString('latin1')).toBe('\0asm')
      expect(run('wasm', 'named.ents').stderr.toString()).toBe('Wrote 34 bytes to named.wasm\n')
      expect(existsSync(join(dir, 'named.ents.wasm'))).toBe(false)
    } finally {
      await rm(dir, { recursive: true })
    }
  })
})

describe('check errors on the command line', () => {
  const message = 'index 2 out of bounds for *[2]u32, in third(n = 2)'

  test('an error inside an instance is followed by the calls it was required from', async () => {
    const { file, exitCode, stderr } = await encantis('check')
    expect(exitCode).toBe(1)
    expect(stderr).toBe(`${file}:2:55: ${message}\n  required from ${file}:4:27\n`)
  })

  test('check --json carries them as notes', async () => {
    const { file, exitCode, stdout } = await encantis('check', '--json')
    expect(exitCode).toBe(1)
    expect(JSON.parse(stdout)).toEqual([
      { file, line: 2, col: 55, message, notes: [{ file, line: 4, col: 27, message: 'required from' }] },
    ])
  })

  // One printer serves every command that checks before it does its work.
  for (const command of ['compile', 'wasm', 'test', 'run']) {
    test(`${command} prints the same lines`, async () => {
      const { file, exitCode, stderr } = await encantis(command)
      expect(exitCode).toBe(1)
      expect(stderr).toContain(`${file}:2:55: ${message}\n  required from ${file}:4:27\n`)
    })
  }
})

// meta.json names the file it is of by the file's name, on every platform.
test('meta names its file', async () => {
  const { stdout } = await encantis('meta')
  expect(JSON.parse(stdout).src).toBe('file://./shapes.ents')
})

// A library that checks on its own, used by a module whose array it cannot
// serve: the error is in the instance of the library's generic, found only
// once the other module asks for it, after the library was checked. It stops
// the build, and the call that asked is said where it is, in the other file.
describe('check errors across modules', () => {
  const LIB = `export func bucket(comptime K: int, k: K, n: u32) -> u32 => k to u32 % n
export func third(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]
`
  const MAIN = `import "./lib" "bucket" func bucket(comptime K: int, k: K, n: u32) -> u32
import "./lib" "third" func third(comptime n: u32, xs: *[n]u32) -> u32
data two = [1:u32, 2]
export func f() -> u32 => third(two)
`
  const lib = 'index 2 out of bounds for *[2]u32, in third(n = 2)'
  const main = 'third(n = 2) cannot be instantiated: index 2 out of bounds for *[2]u32 (lib.ents:2:62)'

  async function run(command: string, ...flags: string[]) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'lib.ents'), LIB)
      await writeFile(join(dir, 'main.ents'), MAIN)
      const run = Bun.spawnSync([process.execPath, CLI, command, join(dir, 'main.ents'), ...flags])
      return { dir, exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString() }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test("the note is in the file of the call that asked, and that call has an error of its own", async () => {
    const { dir, exitCode, stderr } = await run('check')
    expect(exitCode).toBe(1)
    expect(stderr).toBe(`${join(dir, 'lib.ents')}:2:62: ${lib}\n  required from ${join(dir, 'main.ents')}:4:27\n${join(dir, 'main.ents')}:4:27: ${main}\n`)
  })

  test('check --json carries the note with its file', async () => {
    const { dir, stdout } = await run('check', '--json')
    expect(JSON.parse(stdout)).toEqual([
      { file: join(dir, 'lib.ents'), line: 2, col: 62, message: lib, notes: [{ file: join(dir, 'main.ents'), line: 4, col: 27, message: 'required from' }] },
      { file: join(dir, 'main.ents'), line: 4, col: 27, message: main },
    ])
  })

  test('a query on a file that imports a generic answers from its program', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'lib.ents'), LIB)
      await writeFile(join(dir, 'main.ents'), `${MAIN}export func g(x: u32) -> u32 => x.bucket(16)\n`)
      const run = Bun.spawnSync([process.execPath, CLI, 'hover', `${join(dir, 'main.ents')}:5:35`])
      expect(run.stdout.toString()).toBe('generic bucket: func(k: u32, n: u32) -> u32 — bucket(x, 16); calls bucket(K = u32)\n')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  for (const command of ['compile', 'wasm']) {
    test(`${command} stops at the error in the module checked first`, async () => {
      const { exitCode, stdout, stderr } = await run(command)
      expect(exitCode).toBe(1)
      expect(stdout).toBe('')
      expect(stderr).toContain(lib)
    })
  }
})

// #40: two modules that declared memory passed check, and compile and wasm
// stopped with a stack trace.
describe('two memory declarations in a program', () => {
  async function run(command: string) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'lib.ents'), 'export memory 2\nexport func one() -> u32 => 1\n')
      await writeFile(join(dir, 'main.ents'), 'import "./lib" ("one" func one() -> u32)\nmemory 4\nexport func two() -> u32 => one() + 1\n')
      const out = join(dir, 'out')
      const run = Bun.spawnSync([process.execPath, CLI, command, join(dir, 'main.ents'), ...(command === 'check' ? [] : ['-o', out])])
      return { exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString(), wrote: existsSync(out) }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  for (const command of ['check', 'compile', 'wasm']) {
    test(`${command} reports the second, in main.ents, and writes nothing`, async () => {
      const { exitCode, stdout, stderr, wrote } = await run(command)
      expect(exitCode).toBe(1)
      expect(stdout).toBe('')
      expect(wrote).toBe(false)
      expect(stderr.trim()).toMatch(/main\.ents:2:1: memory is already declared: a program has one memory declaration at most \(first declared at lib\.ents:1:1\)$/)
      expect(stderr).not.toContain('    at ')
    })
  }
})

// Code nested deeper than wabt reads (reference 2.12) is one error, at its
// function, where the module is written out; wabt is not given it, since on
// such code it fails, or never finishes.
describe('code nested deeper than wasm text tools read', () => {
  let body = 'acc += 1'
  for (let i = 74; i >= 0; i--) body = `let w${i}: u32 = 0\nwhile w${i} < 1 {\nw${i} += 1\n${body}\n}`
  const DEEP = `export func run() -> u32 {\nlet acc: u32 = 0\n${body}\nreturn acc\n}\ntest "runs" { assert run() == 1 }\n`
  for (const command of ['compile', 'wasm', 'test']) {
    test(`${command} reports it at the function and writes nothing`, async () => {
      const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
      try {
        const file = join(dir, 'deep.ents')
        await writeFile(file, DEEP)
        const out = join(dir, 'out')
        const run = Bun.spawnSync([process.execPath, CLI, command, file, ...(command === 'test' ? [] : ['-o', out])], { timeout: 60000 })
        expect(run.exitCode).toBe(1)
        expect(existsSync(out)).toBe(false)
        const stderr = run.stderr.toString()
        expect(stderr).toContain(`${file}:1:8: function 'run' nests its code 7620 deep in wasm, more than the 7000 that wasm text tools read`)
        expect(stderr).not.toContain('WAT error')
        expect(stderr).not.toContain('    at ')
      } finally {
        await rm(dir, { recursive: true })
      }
    })
  }
})

// A refused global has no type to show, in a file's symbols and in a
// directory's; a signature written over several lines is listed on one.
describe('symbols of a refused global and a function of a type that did not resolve', () => {
  test('are one line each, the global with no type', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = join(dir, 'sym.ents')
      await writeFile(file, 'global gg = -true\nfunc z(\n  a: u32, // the a\n  b: Nope\n) -> u32 => a\n')
      for (const target of [file, dir]) {
        const run = Bun.spawnSync([process.execPath, CLI, 'symbols', target], { timeout: 60000 })
        expect(run.stdout.toString().split('\n').filter(Boolean).map((line) => line.replace(/^.*sym\.ents:/, ''))).toEqual(['1:1 global gg', '2:1 func z: func(a: u32, b: Nope) -> u32'])
      }
    } finally {
      await rm(dir, { recursive: true })
    }
  })
})

// The queries answer for the name where it stands: a local where it is
// defined, the binding of an if let at its name, each name of a for, and a
// field as a field. Before, each was looked up by name, and a rename from one
// edited another (what the query layer answers is tested in the compiler
// package).
describe('editor queries on the command line', () => {
  const PROGRAM = `global x: u32 = 7
type Pt = (x: i32, y: i32)
export func f(p: Pt, xs: []u32, o: ?*u32) -> u32 {
  let s = p.x as u32
  for i, v in xs {
    s += v * i
  }
  if let q = o {
    s += q.*
  }
  for i in 3 {
    s += i
  }
  return s + x
}
`
  async function query(command: string, line: number, col: number, ...flags: string[]) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = join(dir, 'names.ents')
      await writeFile(file, PROGRAM)
      const run = Bun.spawnSync([process.execPath, CLI, command, `${file}:${line}:${col}`, ...flags])
      return { file, exitCode: run.exitCode, stdout: run.stdout.toString() }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('a local defined twice in a function is found from each definition', async () => {
    const first = await query('references', 5, 7)
    expect(first.stdout).toBe(`${first.file}:6:14\n`)
    const second = await query('definition', 12, 10)
    expect(second.stdout).toBe(`${second.file}:11:7 i\n`)
  })

  test('renaming the binding of an if let leaves the value it is taken from', async () => {
    const { file, stdout } = await query('rename', 8, 10, '--json')
    expect(JSON.parse(stdout)).toEqual({
      oldName: 'q',
      locations: [{ file, line: 8, col: 10, length: 1 }, { file, line: 9, col: 10, length: 1 }],
    })
  })

  test('the index and the value of a for are renamed apart', async () => {
    const { file, stdout } = await query('rename', 5, 10)
    expect(stdout).toBe(`v: 2 locations\n  ${file}:5:10\n  ${file}:6:10\n`)
    expect((await query('hover', 5, 7)).stdout).toBe('local i: u32\n')
  })

  test('a field named like a global is not the global', async () => {
    expect((await query('hover', 2, 12)).stdout).toBe('No info\n')
    // Renamed, the field is renamed where Pt declares it and where it is read
    for (const [line, col] of [[2, 12], [4, 13]]) {
      const field = await query('rename', line, col)
      expect(field.stdout).toBe(`x: 2 locations\n  ${field.file}:2:12\n  ${field.file}:4:13\n`)
    }
    expect((await query('hover', 4, 13)).stdout).toBe('field x: i32\n')
    const global = await query('rename', 1, 8)
    expect(global.stdout).toBe(`x: 2 locations\n  ${global.file}:1:8\n  ${global.file}:14:14\n`)
  })
})

// A name files share has its places in each of them, as the language server
// finds them (#735): in the repository that holds the file, or without one,
// in the file's folder
describe('references and rename across files', () => {
  const FILES = {
    'lib.ents': `export func add(a: u32, b: u32) -> u32 => a + b
func twice(a: u32) -> u32 => add(a, a)
export func go() -> u32 => twice(2) + split(13).r
func split(n: u32) -> (q: u32, r: u32) {
  q = n / 10
  r = n % 10
}
`,
    'app/one.ents': `import "../lib" (
  "add" func add(a: u32, b: u32) -> u32
)
export func one() -> u32 => add(1, 2)
`,
    'app/deep/two.ents': `import "../../lib" "add" func plus(a: u32, b: u32) -> u32
export func two() -> u32 => plus(1, 2)
`,
    'top.ents': `import "./lib" "add" func more(a: u32, b: u32) -> u32
export func top() -> u32 => more(1, 2)
`,
    'node_modules/three.ents': `import "../lib" "add" func add(a: u32, b: u32) -> u32
export func three() -> u32 => add(1, 2)
`,
  }
  // A repository has a .git with a HEAD, or in a worktree a file; an empty
  // folder of that name makes none
  async function inFiles(repository: 'folder' | 'worktree' | null, run: (ask: (cwd: string, ...args: string[]) => Promise<{ exitCode: number; lines: string[]; stderr: string }>, dir: string) => Promise<void>) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      for (const [name, text] of Object.entries(FILES)) {
        await mkdir(join(dir, name, '..'), { recursive: true })
        await writeFile(join(dir, name), text)
      }
      if (repository === 'worktree') await writeFile(join(dir, '.git'), 'gitdir: elsewhere\n')
      else await mkdir(join(dir, '.git'))
      if (repository === 'folder') await writeFile(join(dir, '.git/HEAD'), 'ref: refs/heads/main\n')
      await run(async (cwd, ...args) => {
        const found = Bun.spawnSync([process.execPath, CLI, ...args], { cwd: join(dir, cwd), timeout: 60000 })
        // (a path with Windows' separators is the same path; in JSON each is escaped)
        const out = found.stdout.toString().trim().replaceAll(args.includes('--json') ? '\\\\' : '\\', '/')
        return { exitCode: found.exitCode, lines: out.split('\n'), stderr: found.stderr.toString() }
      }, dir)
      // Neither writes a file
      for (const [name, text] of Object.entries(FILES)) expect(await readFile(join(dir, name), 'utf8')).toBe(text)
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('the uses of an export, asked from any file that has it', async () => {
    await inFiles('folder', async (ask) => {
      const ADD = ['lib.ents:2:30', 'app/deep/two.ents:1:31', 'app/deep/two.ents:2:29', 'app/one.ents:2:14', 'app/one.ents:4:29', 'top.ents:1:27', 'top.ents:2:29']
      for (const at of ['lib.ents:1:add', 'lib.ents:2:add', 'app/one.ents:4:add', 'app/one.ents:2:5', 'app/deep/two.ents:2:plus']) {
        expect(await ask('.', 'references', at)).toEqual({ exitCode: 0, lines: ADD, stderr: '' })
      }
      // (the paths are from where it is run)
      expect((await ask('app', 'references', 'one.ents:4:add')).lines).toEqual(['../lib.ents:2:30', 'deep/two.ents:1:31', 'deep/two.ents:2:29', 'one.ents:2:14', 'one.ents:4:29', '../top.ents:1:27', '../top.ents:2:29'])
      expect(JSON.parse((await ask('.', 'references', 'lib.ents:1:add', '--json')).lines[0])).toEqual(ADD.map((place) => {
        const [file, line, col] = place.split(':')
        return { file, line: Number(line), col: Number(col) }
      }))
    })
  })

  test('without a repository, the folder of the file is looked in', async () => {
    await inFiles(null, async (ask) => {
      expect((await ask('.', 'references', 'lib.ents:1:add')).lines).toHaveLength(7)
      // (top.ents is outside it)
      expect((await ask('.', 'references', 'app/one.ents:4:add')).lines).toEqual(['lib.ents:2:30', 'app/deep/two.ents:1:31', 'app/deep/two.ents:2:29', 'app/one.ents:2:14', 'app/one.ents:4:29'])
    })
  })

  test('a worktree is a repository', async () => {
    await inFiles('worktree', async (ask) => {
      expect((await ask('.', 'references', 'app/one.ents:4:add')).lines).toContain('top.ents:2:29')
    })
  })

  test('files git ignores are left out, and no edit is made of them', async () => {
    await inFiles(null, async (ask, dir) => {
      await rm(join(dir, '.git'), { recursive: true })
      expect(Bun.spawnSync(['git', '-C', dir, 'init', '-q']).exitCode).toBe(0)
      await writeFile(join(dir, '.gitignore'), 'app/deep/\n')
      expect((await ask('.', 'references', 'lib.ents:1:add')).lines).toEqual(['lib.ents:2:30', 'app/one.ents:2:14', 'app/one.ents:4:29', 'top.ents:1:27', 'top.ents:2:29'])
      await writeFile(join(dir, '.gitignore'), 'app/\n')
      expect((await ask('.', 'rename', 'lib.ents:1:add')).lines).toEqual(['add: 2 locations', '  lib.ents:1:13', '  lib.ents:2:30', '  lib.ents:1:8 write "add" here, to export it by the name it has'])
    })
  })

  test("a struct's field is defined where its struct declares it, also in another file", async () => {
    await inFiles('folder', async (ask, dir) => {
      const at = async (...args: string[]) => (await ask('.', 'definition', ...args)).lines
      expect(await at('lib.ents:3:r')).toEqual(['lib.ents:4:32 r'])
      await writeFile(join(dir, 'app/pair.ents'), 'export func pair(n: u32) -> (low: u32, high: u32) => (n, n + 1)\n')
      await writeFile(join(dir, 'uses.ents'), 'import "./app/pair" "pair" func pair(n: u32) -> (low: u32, high: u32)\nexport func go(n: u32) -> u32 => pair(n).high\n')
      expect(await at('uses.ents:2:high')).toEqual(['app/pair.ents:1:40 high'])
      expect(JSON.parse((await at('uses.ents:2:high', '--json'))[0])).toEqual({ name: 'high', file: 'app/pair.ents', line: 1, col: 40 })
    })
  })

  test("a struct's field, and a named result", async () => {
    await inFiles('folder', async (ask) => {
      expect((await ask('.', 'references', 'lib.ents:3:r')).lines).toEqual(['lib.ents:3:49', 'lib.ents:6:3'])
      expect((await ask('.', 'references', 'lib.ents:4:r')).lines).toEqual(['lib.ents:3:49', 'lib.ents:6:3'])
    })
  })

  test("an exported type and an enum's variants are renamed in every file, also in a pattern that imports none", async () => {
    await inFiles('folder', async (ask, dir) => {
      await writeFile(join(dir, 'shapes.ents'), 'export type Point = (x: u32)\nexport enum Shape { Dot, At(Point) }\nexport func dot() -> Shape => Dot\n')
      await writeFile(join(dir, 'app/draw.ents'), 'import "../shapes" ("Shape" "At" "Point" type Spot = (x: u32))\nexport func at(p: Spot) -> Shape => At(p)\nexport func n(s: Shape) -> u32 => if let At(p) = s { p.x } elif let Dot = s { 1 } else { 0 }\n')
      expect((await ask('.', 'rename', 'shapes.ents:2:Dot')).lines).toEqual(['Dot: 3 locations', '  shapes.ents:2:21', '  shapes.ents:3:31', '  app/draw.ents:3:69'])
      expect((await ask('.', 'rename', 'shapes.ents:2:At')).lines).toEqual(['At: 4 locations', '  shapes.ents:2:26', '  app/draw.ents:1:30', '  app/draw.ents:2:37', '  app/draw.ents:3:42'])
      expect((await ask('.', 'rename', 'shapes.ents:1:Point')).lines).toEqual(['Point: 3 locations', '  shapes.ents:1:13', '  shapes.ents:2:29', '  app/draw.ents:1:35'])
      expect((await ask('.', 'references', 'app/draw.ents:3:Dot')).lines).toEqual(['shapes.ents:3:31', 'app/draw.ents:3:69'])
      const refused = await ask('.', 'rename', 'app/draw.ents:2:At')
      expect([refused.exitCode, refused.stderr.trim()]).toEqual([1, "'At' is imported by its name alone, which is the name it is exported by: rename it in the file that exports it"])
    })
  })

  test('a name imported alone is renamed where it is exported, and stays the name exported', async () => {
    await inFiles('folder', async (ask, dir) => {
      const one = 'import "../lib" ("add")\nexport func one() -> u32 => add(1, 2)\n'
      await writeFile(join(dir, 'app/one.ents'), one)
      expect((await ask('.', 'references', 'app/one.ents:2:add')).lines).toContain('app/one.ents:2:29')
      // (at the import too, where the line names it in quotes)
      expect((await ask('.', 'hover', 'app/one.ents:1:add')).lines).toEqual(['func add: func(a: u32, b: u32) -> u32'])
      expect((await ask('.', 'references', 'app/one.ents:1:add')).lines).toContain('app/one.ents:2:29')
      const refused = await ask('.', 'rename', 'app/one.ents:2:add')
      expect([refused.exitCode, refused.stderr]).toEqual([1, expect.stringContaining("'add' is imported by its name alone, which is the name it is exported by")])
      expect((await ask('.', 'rename', 'lib.ents:1:add')).lines).toEqual(['add: 2 locations', '  lib.ents:1:13', '  lib.ents:2:30', '  lib.ents:1:8 write "add" here, to export it by the name it has'])
      // (also where one imported with its declaration is imported again)
      await writeFile(join(dir, 'app/one.ents'), 'import "../lib" ("add" func add(a: u32, b: u32) -> u32 "add")\nexport func one() -> u32 => add(1, 2)\n')
      for (const at of ['2:add', '1:add']) expect((await ask('.', 'rename', `app/one.ents:${at}`)).stderr).toContain("'add' is imported by its name alone")
      expect((await ask('.', 'rename', 'lib.ents:1:add')).lines[0]).toBe('add: 2 locations')
      await writeFile(join(dir, 'app/one.ents'), FILES['app/one.ents'])
    })
  })

  test('a brand is renamed in the quotes of each import of it, however it is imported', async () => {
    await inFiles('folder', async (ask, dir) => {
      await writeFile(join(dir, 'ids.ents'), 'export type RopeId = brand u32\n')
      await writeFile(join(dir, 'app/alone.ents'), 'import "../ids" ("RopeId")\nexport func f(a: RopeId) -> u32 => a as u32\n')
      await writeFile(join(dir, 'app/other.ents'), 'import "../ids" "RopeId" type Rope = brand u32\nexport func f(a: Rope) -> u32 => a as u32\n')
      await writeFile(join(dir, 'app/written.ents'), 'import "../ids" "RopeId" type RopeId = brand u32\nexport func f(a: RopeId) -> u32 => a as u32\n')
      const { lines } = await ask('.', 'rename', 'ids.ents:1:RopeId')
      expect(lines[0]).toBe('RopeId: 7 locations')
      expect(lines.slice(1).map((l) => l.trim()).sort()).toEqual(['app/alone.ents:1:19', 'app/alone.ents:2:18', 'app/other.ents:1:18', 'app/written.ents:1:18', 'app/written.ents:1:31', 'app/written.ents:2:18', 'ids.ents:1:13'])
    })
  })

  test('an export is renamed where files import it by the same name, and the edits made check', async () => {
    await inFiles('folder', async (ask, dir) => {
      const found = JSON.parse((await ask('.', 'rename', 'lib.ents:1:add', '--json')).lines[0]) as { locations: { file: string; line: number; col: number; length: number }[]; exports: { file: string; line: number; col: number; insert: string }[] }
      const at = (p: { file: string; line: number; col: number }) => `${p.file}:${p.line}:${p.col}`
      expect(found.locations.map(at)).toEqual(['lib.ents:1:13', 'lib.ents:2:30', 'app/one.ents:2:14', 'app/one.ents:4:29'])
      expect(found.exports).toEqual([{ file: 'lib.ents', line: 1, col: 8, insert: '"add" ' }])
      expect((await ask('.', 'rename', 'lib.ents:1:add')).lines).toEqual(['add: 4 locations', ...found.locations.map((p) => `  ${at(p)}`), '  lib.ents:1:8 write "add" here, to export it by the name it has'])
      // In a file that imports it, it is that file's name alone
      expect((await ask('.', 'rename', 'app/one.ents:4:add')).lines).toEqual(['add: 2 locations', '  app/one.ents:2:14', '  app/one.ents:4:29'])
      // The edits, made from the last to the first
      const edits = [...found.locations.map((p) => ({ ...p, text: 'sum' })), ...found.exports.map((p) => ({ ...p, length: 0, text: p.insert }))]
      const texts: Record<string, string> = { ...FILES }
      for (const { file, line, col, length, text } of edits.sort((a, b) => b.line - a.line || b.col - a.col)) {
        const lines = texts[file].split('\n')
        lines[line - 1] = lines[line - 1].slice(0, col - 1) + text + lines[line - 1].slice(col - 1 + length)
        texts[file] = lines.join('\n')
      }
      expect(texts['lib.ents']).toStartWith('export "add" func sum(')
      for (const name of ['lib.ents', 'app/one.ents']) await writeFile(join(dir, name), texts[name])
      for (const name of ['app/one.ents', 'app/deep/two.ents', 'top.ents']) expect((await ask('.', 'check', name)).exitCode).toBe(0)
      for (const name of ['lib.ents', 'app/one.ents'] as const) await writeFile(join(dir, name), FILES[name])
    })
  })
})

// A field is named in the files whose programs hold the file that declares it,
// and in those that declare its struct again behind an import (#739)
describe("a struct's field across files", () => {
  const FIELDS = {
    'lib.ents': 'type P = (xx: u32, yy: u32)\nexport func mk() -> P => P(1, 2)\nexport func pair(n: u32) -> (tens: u32, ones: u32) => (tens: n / 10, ones: n % 10)\n',
    'app/mid.ents': 'import "../lib" (\n  "mk" func mk() -> Q\n  "pair" func pair(n: u32) -> (tens: u32, ones: u32)\n)\ntype Q = (xx: u32, yy: u32)\nexport func two() -> u32 { let q: Q = mk()  return q.xx + pair(42).ones }\n',
    'top.ents': 'import "./app/mid" "two" func two() -> u32\ntype R = (xx: u32)\nexport func top() -> u32 => two() + R(1).xx\n',
    'broken.ents': 'import "./lib" "pair" func pair(n: u32) -> (tens: u32, ones: u32)\nimport "./gone" "g" func g() -> u32\nexport func f() -> u32 => pair(1).ones + g()\n',
  }
  test('references and rename in every file that names it, and a warning for a file that does not load', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      for (const [name, text] of Object.entries(FIELDS)) {
        await mkdir(join(dir, name, '..'), { recursive: true })
        await writeFile(join(dir, name), text)
      }
      await mkdir(join(dir, '.git'))
      await writeFile(join(dir, '.git/HEAD'), 'ref: refs/heads/main\n')
      const ask = (...args: string[]) => {
        const run = Bun.spawnSync([process.execPath, CLI, ...args], { cwd: dir, timeout: 60000 })
        return { lines: run.stdout.toString().trim().replaceAll('\\', '/').split('\n'), stderr: run.stderr.toString() }
      }
      const unloaded = 'Warning: there may be more, as not every file was looked in:'
      // From lib.ents, its own use and mid.ents's (the import's is a declaration)
      const ones = ask('references', 'lib.ents:3:ones')
      expect(ones.lines).toEqual(['lib.ents:3:70', 'app/mid.ents:6:68'])
      expect(ones.stderr).toContain(`${unloaded} `)
      expect(ones.stderr).toContain('broken.ents does not load with the files it imports')
      // mid.ents's Q is lib.ents's P, which mk gives; top.ents's R is another
      for (const at of ['lib.ents:1:xx', 'app/mid.ents:5:xx', 'app/mid.ents:6:xx']) {
        expect(ask('references', at).lines).toEqual(['app/mid.ents:6:54'])
      }
      expect(ask('rename', 'app/mid.ents:6:xx').lines).toEqual(['xx: 3 locations', '  app/mid.ents:5:11', '  app/mid.ents:6:54', '  lib.ents:1:11'])
      // Nothing is written
      for (const [name, text] of Object.entries(FIELDS)) expect(await readFile(join(dir, name), 'utf8')).toBe(text)
    } finally {
      await rm(dir, { recursive: true })
    }
  })
})

// In a generic's body a name is what it is in each instance: hover prints the
// type it is declared with and its type in each instance, and references
// from one of several functions of a name list the calls that call it.
describe('generics on the command line', () => {
  const PROGRAM = `func eq_u32(a: u32, b: u32) -> bool => a == b
func eq_f64(a: f64, b: f64) -> bool => a == b
func eq_i64(a: i64, b: i64) -> bool => a == b
func index_of(comptime T: type, xs: []T, x: T, comptime eq: (T, T) -> bool) -> u32 {
  for i, y in xs {
    return i when eq(y, x)
  }
  return xs.len
}
data us = [1:u32, 2, 3]
data fs = [1.0:f64, 2.0]
export func f() -> u32 => index_of(us, 2, eq_u32) + index_of(fs, 2.0, eq_f64)
`
  async function query(command: string, at: string, ...flags: string[]) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = join(dir, 'generic.ents')
      await writeFile(file, PROGRAM)
      const run = Bun.spawnSync([process.execPath, CLI, command, `${file}:${at}`, ...flags])
      return { file, exitCode: run.exitCode, stdout: run.stdout.toString() }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('hover in a generic\'s body', async () => {
    expect((await query('hover', '4:42')).stdout).toBe('local x: T — in index_of(T = u32, eq = eq_u32): u32; in index_of(T = f64, eq = eq_f64): f64\n')
    expect((await query('hover', '4:24')).stdout).toBe('type parameter T: type — in index_of(T = u32, eq = eq_u32): u32; in index_of(T = f64, eq = eq_f64): f64\n')
    expect((await query('hover', '6:19')).stdout).toBe(
      'comptime parameter eq: (T, T) -> bool — in index_of(T = u32, eq = eq_u32): eq_u32(a: u32, b: u32) -> bool; in index_of(T = f64, eq = eq_f64): eq_f64(a: f64, b: f64) -> bool\n',
    )
    expect((await query('hover', '12:53')).stdout).toBe('generic index_of: func(xs: []f64, x: f64) -> u32 — calls index_of(T = f64, eq = eq_f64)\n')
    expect(JSON.parse((await query('hover', '4:42', '--json')).stdout)).toEqual({
      name: 'x', type: 'T', kind: 'local', instances: [{ in: ['index_of(T = u32, eq = eq_u32)'], type: 'u32' }, { in: ['index_of(T = f64, eq = eq_f64)'], type: 'f64' }],
    })
  })

  test('references to a function given for a comptime function parameter', async () => {
    const u32 = await query('references', '1:6')
    expect(u32.stdout).toBe(`${u32.file}:12:43\n`)
    // Nothing gives eq_i64.
    expect((await query('references', '3:6')).stdout).toBe('')
    const call = await query('definition', '6:19')
    expect(call.stdout).toBe(`${call.file}:4:57 eq\n`)
  })
})

// `wasm -O` and `wasm --release` optimize with binaryen in this process, the
// version package.json pins (wasm.ts). The program returns a struct of three
// u64 as three values, which binaryen's -Oz grows (today 146 bytes
// unoptimized, 158 with -O, 136 with --release), and fills memory with
// memory.fill (bulk memory).
describe('optimized builds', () => {
  const PROGRAM = `type P = (x: u64, y: u64, z: u64)
export func add(a: P, b: P) -> P => (a.x + b.x, a.y + b.y, a.z + b.z)
export func dbl(a: P) -> P => add(add(a, a), add(a, a))

data buf = mut [0:u8; 64]
export func clear() {
  buf[..] = 0
}
`
  const root = join(import.meta.dir, '../../..')
  const binaryenPath = Bun.resolveSync('binaryen', root)
  const binaryenVersion = JSON.parse(readFileSync(join(binaryenPath, '../package.json'), 'utf8')).version

  // `encantis wasm <file> -o <dir>/out.wasm [flags]` on PROGRAM, or on an
  // example; `preload` is a script bun runs before the command.
  async function wasm(flags: string[], { example = '', preload = '' } = {}) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = example ? join(root, example) : join(dir, 'program.ents')
      if (!example) await writeFile(file, PROGRAM)
      const pre: string[] = []
      if (preload) {
        await writeFile(join(dir, 'preload.ts'), preload)
        pre.push('--preload', join(dir, 'preload.ts'))
      }
      const out = join(dir, 'out.wasm')
      const run = Bun.spawnSync([process.execPath, ...pre, CLI, 'wasm', file, '-o', out, ...flags])
      const written = existsSync(out) ? new Uint8Array(readFileSync(out)) : null
      return { exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString(), written }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  // --version names the binaryen it optimizes with: two builds are of the
  // same tools when their versions say the same.
  test('--version names binaryen', () => {
    const run = Bun.spawnSync([process.execPath, CLI, '--version'])
    expect(run.stdout.toString()).toBe(`encantis dev (binaryen ${binaryenVersion})\n`)
  })

  // The same source and the same encantis give the same bytes: nothing in a
  // release build depends on the run (an example with imports and generics).
  test('--release twice gives the same bytes', async () => {
    const example = 'examples/containers/main.ents'
    const first = await wasm(['--release'], { example })
    const second = await wasm(['--release'], { example })
    expect(first.exitCode).toBe(0)
    expect(first.written?.length).toBeGreaterThan(0)
    expect(second.written).toEqual(first.written)
  }, 60_000)

  // --release is never larger than the module unoptimized, nor than -O's.
  // --size --json says each size, and the optimized one is the file's.
  test('--release keeps the smallest module, and --size --json says how big it is', async () => {
    const optimize = await wasm(['-O', '--size', '--json'])
    const release = await wasm(['--release', '--size', '--json'])
    const o = JSON.parse(optimize.stdout)
    const r = JSON.parse(release.stdout)
    expect(o.optimized).toBe(optimize.written?.length)
    expect(r.optimized).toBe(release.written?.length)
    expect(r.unoptimized).toBe(o.unoptimized)
    expect(r.optimized).toBeLessThanOrEqual(Math.min(o.unoptimized, o.optimized))
    expect(r.gzip).toBeGreaterThan(0)
    expect(r.brotli).toBeGreaterThan(0)
  }, 60_000)

  // As text, a name and a number a line, the optimized size with its change;
  // a build that does not optimize has no optimized line.
  test('--size as text', async () => {
    const plain = await wasm(['--size'])
    expect(plain.stdout).toMatch(new RegExp(`^unoptimized  ${plain.written?.length}\ngzip {9}\\d+\nbrotli {7}\\d+\n$`))
    const optimized = await wasm(['-O', '--size'])
    expect(optimized.stdout).toMatch(/^unoptimized {2}\d+\noptimized {4}\d+ {2}[-+]?\d+\.\d%\ngzip {9}\d+\nbrotli {7}\d+\n$/)
  }, 60_000)

  // --size without -o only measures: it writes no file beside the source,
  // and --json names none (#622)
  test('--size without -o writes nothing', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'program.ents'), PROGRAM)
      for (const flags of [['--size'], ['--size', '--json']]) {
        const run = Bun.spawnSync([process.execPath, CLI, 'wasm', 'program.ents', ...flags], { cwd: dir })
        expect(run.exitCode).toBe(0)
        expect(run.stderr.toString()).not.toContain('Wrote')
        expect(existsSync(join(dir, 'program.wasm'))).toBe(false)
        if (flags.includes('--json')) expect(Object.keys(JSON.parse(run.stdout.toString()))).toEqual(['unoptimized', 'optimized', 'gzip', 'brotli'])
        else expect(run.stdout.toString()).toMatch(/^unoptimized {2}\d+\n/)
      }
    } finally {
      await rm(dir, { recursive: true })
    }
  }, 60_000)

  // --help said that every command writes to stdout without -o (#455)
  test('without -o, wasm writes next to the source and compile to stdout, as --help says', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'program.ents'), PROGRAM)
      const spawn = (...args: string[]) => Bun.spawnSync([process.execPath, CLI, ...args], { cwd: dir })
      expect(spawn('compile', 'program.ents').stdout.toString()).toContain('(module')
      expect(existsSync(join(dir, 'program.wasm'))).toBe(false)
      const wasm = spawn('wasm', 'program.ents')
      expect(wasm.stdout.toString()).toBe('')
      expect(wasm.stderr.toString()).toContain('to program.wasm')
      expect(existsSync(join(dir, 'program.wasm'))).toBe(true)
      expect(spawn('--help').stdout.toString()).toContain('(default: stdout; for a.ents, wasm writes a.wasm and lib\n                  the directory a-lib, both next to the source)')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // A flag where -o's file name should be is no file name: -o --help writes
  // no file named --help
  test('-o takes no flag as its file', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'program.ents'), PROGRAM)
      const run = Bun.spawnSync([process.execPath, CLI, 'wasm', 'program.ents', '-o', '--help'], { cwd: dir })
      expect(run.exitCode).toBe(1)
      expect(run.stderr.toString()).toContain('Error: -o requires an output file')
      expect(existsSync(join(dir, '--help'))).toBe(false)
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // binaryen as a preloaded script gives it to the command: not there,
  // refusing the module (it does not validate without multi-value and bulk
  // memory), or throwing (binaryen aborts on memory.fill when asked for bulk
  // memory without bulk-memory-opt).
  const fakeBinaryen = (how: 'missing' | 'invalid' | 'throws') => {
    const real = how === 'missing' ? 'null' : `(await import(${JSON.stringify(pathToFileURL(binaryenPath).href)})).default`
    const features = how === 'invalid' ? 'BulkMemory: 0, BulkMemoryOpt: 0, Multivalue: 0' : 'BulkMemoryOpt: 0'
    return `const real = ${real}
Bun.plugin({
  name: 'binaryen ${how}',
  setup(build) {
    build.module('binaryen', () => {
      if (!real) throw new Error('Cannot find package "binaryen"')
      const Features = { ...real.Features, ${features} }
      return { exports: { default: Object.create(real, { Features: { value: Features } }) }, loader: 'object' }
    })
  },
})
`
  }

  // When binaryen can't optimize, -O says so and writes the module
  // unoptimized; with --strict-opt, and always with --release, the command
  // exits 1 and writes nothing.
  test('without binaryen, -O falls back, --strict-opt and --release fail', async () => {
    const preload = fakeBinaryen('missing')
    const missing = `binaryen ${binaryenVersion} could not be loaded: Cannot find package "binaryen"`
    const optimize = await wasm(['-O', '--size', '--json'], { preload })
    expect(optimize.exitCode).toBe(0)
    expect(optimize.stderr).toContain(`Warning: ${missing}; writing the unoptimized module (--strict-opt makes this an error)\n`)
    expect(JSON.parse(optimize.stdout)).toMatchObject({ unoptimized: optimize.written?.length, optimized: null })

    // --size without -o writes nothing, and says it measures
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      await writeFile(join(dir, 'preload.ts'), preload)
      await writeFile(join(dir, 'program.ents'), PROGRAM)
      const run = Bun.spawnSync([process.execPath, '--preload', join(dir, 'preload.ts'), CLI, 'wasm', 'program.ents', '-O', '--size'], { cwd: dir })
      expect(run.exitCode).toBe(0)
      expect(run.stderr.toString()).toContain('; measuring the unoptimized module')
      expect(existsSync(join(dir, 'program.wasm'))).toBe(false)
    } finally {
      await rm(dir, { recursive: true })
    }

    for (const flags of [['-O', '--strict-opt'], ['--release']]) {
      const strict = await wasm(flags, { preload })
      expect(strict.exitCode).toBe(1)
      expect(strict.written).toBeNull()
      const flag = flags.at(-1)
      expect(strict.stderr).toBe(`Error: ${missing}\nNothing written: ${flag} does not fall back to the unoptimized module\n`)
    }
  }, 60_000)

  test('--release fails when binaryen refuses the module or throws', async () => {
    const invalid = await wasm(['--release'], { preload: fakeBinaryen('invalid') })
    expect(invalid.exitCode).toBe(1)
    expect(invalid.written).toBeNull()
    expect(invalid.stderr).toContain('Error: the module does not validate in binaryen (its report is above)\n')
    const throws = await wasm(['--release'], { preload: fakeBinaryen('throws') })
    expect(throws.exitCode).toBe(1)
    expect(throws.written).toBeNull()
    expect(throws.stderr).toContain('Error: binaryen failed: Aborted(')
  }, 60_000)

  // binaryen assumes traps happen (wasm.ts), so the release build of a loop
  // does what the unoptimized one does: a walk that leaves memory traps at
  // the first element past it (#161), and a pass that assigns i past a
  // signed count is the last (#257).
  test('an empty range of the empty slice at address 0 is copied and filled as one at 8, in a release build too', async () => {
    const source = `export memory 1
data buf = mut [0:u8; 16]
global null: u32 = 0
func empty() -> []mut u8 => (null as [*]mut u8, 0)
export func cpfrom(s: []u8, n: u32) -> u32 {
  let r = s[..n] ?? "x"
  buf[0..r.len] = r
  return r.len + 10
}
export func cpfrom2(s: []u8, n: u32) -> u32 {
  if let r = s[..n] {
    if let d = buf[..r.len] { d[..] = r }
    return r.len + 10
  }
  return 0
}
export func fillm(s: []mut u8, n: u32) -> u32 {
  if let r = s[..n] {
    r[..] = 7
    return r.len + 10
  }
  return 0
}
export func fillz(s: []mut u8, n: u32) -> u32 {
  if let r = s[..n] {
    r[..] = 0
    return r.len + 10
  }
  return 0
}
export func cpto(s: []mut u8, n: u32) -> u32 {
  if let r = s[..n] {
    if let b = buf[..r.len] { r[..] = b }
    return r.len + 10
  }
  return 0
}
export func defaults(n: u32) -> u32 => cpfrom(empty(), n) + cpfrom2(empty(), n) + fillm(empty(), n) + fillz(empty(), n) + cpto(empty(), n)
`
    const debug = await watToWasm('empty.ents', watOfSource(source))
    for (const wasm of [debug, await optimizeWasm(debug, 'release')]) {
      const m = (await WebAssembly.instantiate(wasm, {})).instance.exports as Record<string, (...args: number[]) => number>
      expect([m.cpfrom(0, 0, 0), m.cpfrom2(0, 0, 0), m.fillm(0, 0, 0), m.fillz(0, 0, 0), m.cpto(0, 0, 0)]).toEqual([10, 10, 10, 10, 10])
      expect(m.defaults(0)).toBe(50)
      // One past the empty slice: none
      expect([m.cpfrom(0, 0, 1), m.cpfrom2(0, 0, 1), m.fillm(0, 0, 1), m.fillz(0, 0, 1), m.cpto(0, 0, 1)]).toEqual([11, 0, 0, 0, 0])
    }
  }, 60_000)

  test('a release build keeps what a loop does', async () => {
    const source = `
export func count32(s: []u32) -> u32 {
  let n: u32 = 0
  for x in s { n += 1 }
  return n
}
export func huge(a: u32) -> u32 {
  let t: u32 = 0
  let p = a as *[1073741823]u32
  for x in p {
    t += 1
    break when t == 100000
  }
  return t
}
export func high(n: i32) -> u32 {
  let t: u32 = 0
  for i in n {
    t += 1
  }
  return t
}
`
    const debug = await watToWasm('loops.ents', watOfSource(source))
    for (const wasm of [debug, await optimizeWasm(debug, 'release')]) {
      const m = (await WebAssembly.instantiate(wasm, {})).instance.exports as Record<string, (...args: number[]) => number>
      expect(m.count32(65536 - 16, 4)).toBe(4)
      expect(() => m.count32(64, 0x40000001)).toThrow('Out of bounds')
      expect(() => m.huge(4096)).toThrow('Out of bounds')
      expect([m.high(5), m.high(-5)]).toEqual([5, 0])
    }
  }, 60_000)

  // release() has a try that runs binaryen's rse pass once before -Oz, and
  // keeps it where it is the smallest: this module is 4 bytes smaller with it
  // (119 bytes against 123, with the binaryen package.json pins; its tree's
  // children are an optional many-pointer and a count, of which the host's
  // call checks nothing, so the export is the function itself). Without the
  // pass, here a binaryen whose runPasses does nothing, that try is the plain
  // -Oz one. (#172; without the try, release builds of examples/ and lib/
  // are 45 bytes larger.)
  test('--release keeps the try that runs rse first where it is smaller', async () => {
    const source = `export "mem" memory
type Tree = (kids: ?[*]Tree, n: u32, v: u32)
export func depth(t: Tree) -> u32 {
  let deepest: u32 = 0
  if let kids = t.kids {
    for i in t.n {
      deepest = max(deepest, depth(kids[i]))
    }
  }
  return deepest + 1
}
`
    const binaryen = (await import('binaryen')).default
    const noPasses = Object.create(binaryen)
    noPasses.readBinary = (bytes: Uint8Array) => {
      const module = binaryen.readBinary(bytes)
      module.runPasses = () => {}
      return module
    }
    const debug = await watToWasm('rse.ents', watOfSource(source))
    const withRse = await optimizeWasm(debug, 'release')
    const withoutRse = await optimizeWasm(debug, 'release', async () => noPasses)
    expect(withRse.length).toBeLessThan(withoutRse.length)
  }, 60_000)
})

// encantis test gives each imported global the zero of its type.
describe('encantis test and imported globals', () => {
  async function runTests(source: string) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = join(dir, 'globals.ents')
      await writeFile(file, source)
      const run = Bun.spawnSync([process.execPath, CLI, 'test', file])
      return { exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString() }
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('a module that imports globals has its tests run', async () => {
    const { exitCode, stdout } = await runTests('import "env" (\n  "f" global f: f64\n  "n" global n: u32\n)\ntest "zeros" {\n  assert f == 0.0\n  assert n == 0\n}\n')
    expect(stdout).toContain('pass: zeros')
    expect(exitCode).toBe(0)
  })

  // A memory too small for the data once kept the module from starting: it
  // is now refused where the program is built, at the declaration (#53).
  test('a memory too small for the data is refused where it is built', async () => {
    const { exitCode, stderr } = await runTests('memory 1\ndata big = [1:u8; 70000]\nexport func f() -> u32 => big.len\ntest "never runs" {\n  assert true\n}\n')
    expect(stderr).toContain(':1:1: memory minimum 1 is too small for the data: it ends at 70008 bytes, which needs 2 pages')
    expect(exitCode).toBe(1)
  })
})

// `encantis lsp`: the language server on stdin and stdout, as an editor or an
// agent starts it. What the server answers is tested in the lsp package; here,
// that the command serves it: it starts with no file, writes the protocol and
// nothing else on stdout, finds the workspace's files itself, and ends when
// the client says exit.
describe('the language server on the command line', () => {
  interface Message {
    id?: number
    method?: string
    params?: unknown
    result?: unknown
    error?: { message: string }
  }

  // A client of the server: messages framed as the protocol frames them, and
  // what the server writes, in which anything but a frame is kept as stray.
  function client(server: Bun.Subprocess<'pipe', 'pipe', 'pipe'>) {
    let id = 0
    const answers = new Map<number, (message: Message) => void>()
    const notifications: Message[] = []
    let heard = () => {}
    let stray = ''
    const send = (message: Message) => {
      const body = JSON.stringify({ jsonrpc: '2.0', ...message })
      server.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`)
      server.stdin.flush()
    }
    const read = async () => {
      let buffer = Buffer.alloc(0)
      for await (const chunk of server.stdout) {
        buffer = Buffer.concat([buffer, chunk])
        for (;;) {
          const end = buffer.indexOf('\r\n\r\n')
          if (end < 0) break
          const length = /^Content-Length: (\d+)$/.exec(buffer.subarray(0, end).toString())
          if (!length) {
            stray += buffer.toString()
            buffer = Buffer.alloc(0)
            break
          }
          const start = end + 4
          if (buffer.length < start + Number(length[1])) break
          const message: Message = JSON.parse(buffer.subarray(start, start + Number(length[1])).toString())
          buffer = buffer.subarray(start + Number(length[1]))
          // A request of the server's (to register a capability) gets an
          // empty answer.
          if (message.method !== undefined && message.id !== undefined) send({ id: message.id, result: null })
          else if (message.method !== undefined) {
            notifications.push(message)
            heard()
          } else if (message.id !== undefined) answers.get(message.id)?.(message)
        }
      }
    }
    read()
    return {
      stray: () => stray,
      notify: (method: string, params: unknown) => send({ method, params }),
      request: <T>(method: string, params: unknown) =>
        new Promise<T>((resolve, reject) => {
          answers.set(++id, (message) => (message.error ? reject(new Error(message.error.message)) : resolve(message.result as T)))
          send({ id, method, params })
        }),
      // The first notification of a method that holds
      notification: async <T>(method: string, holds: (params: T) => boolean) => {
        for (;;) {
          const found = notifications.find((m) => m.method === method && holds(m.params as T))
          if (found) return found.params as T
          await new Promise<void>((resolve) => {
            heard = resolve
          })
        }
      },
    }
  }

  test('serves a workspace over stdin and stdout, and exits when told to', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-lsp-'))
    try {
      await writeFile(join(dir, 'util.ents'), 'export func add(a: i32, b: i32) -> i32 => a + b\n')
      // Not a file of the workspace's own
      await mkdir(join(dir, 'node_modules'))
      await writeFile(join(dir, 'node_modules', 'dep.ents'), 'export func dep() -> i32 => 1\n')
      const server = Bun.spawn([process.execPath, CLI, 'lsp'], { stdin: 'pipe', stdout: 'pipe', stderr: 'pipe' })
      const lsp = client(server)
      const root = pathToFileURL(dir).href
      const started = await lsp.request<{ capabilities: { hoverProvider?: boolean; workspaceSymbolProvider?: boolean } }>('initialize', {
        processId: null,
        rootUri: root,
        workspaceFolders: [{ uri: root, name: 'workspace' }],
        capabilities: {},
      })
      expect(started.capabilities.hoverProvider).toBe(true)
      expect(started.capabilities.workspaceSymbolProvider).toBe(true)
      lsp.notify('initialized', {})

      // A document is checked as it is opened
      const main = pathToFileURL(join(dir, 'main.ents')).href
      lsp.notify('textDocument/didOpen', { textDocument: { uri: main, languageId: 'encantis', version: 1, text: 'export func f() -> u32 {\n  return true\n}\n' } })
      const published = await lsp.notification<{ uri: string; diagnostics: { message: string; range: { start: { line: number } } }[] }>(
        'textDocument/publishDiagnostics',
        (params) => params.uri === main,
      )
      expect(published.diagnostics.map((d) => [d.range.start.line, d.message])).toEqual([[1, 'cannot assign bool to u32']])

      // The open document's declarations and those of the files found on
      // disk (by file name: on Windows the server writes the drive as VS
      // Code does, file:///c:/)
      const symbols = await lsp.request<{ name: string; location: { uri: string } }[]>('workspace/symbol', { query: '' })
      expect(symbols.map((s) => [s.name, s.location.uri.split('/').pop()]).sort()).toEqual([
        ['add', 'util.ents'],
        ['f', 'main.ents'],
      ])

      await lsp.request('shutdown', null)
      lsp.notify('exit', null)
      expect(await server.exited).toBe(0)
      expect(lsp.stray()).toBe('')
    } finally {
      await rm(dir, { recursive: true })
    }
  }, 30000)
})

// The Claude Code plugin (plugins/encantis) starts the server as `encantis
// lsp`, for the files the VS Code extension takes as Encantis, under the
// same language id.
test('the Claude Code plugin runs `encantis lsp` for .ents files', () => {
  const root = join(import.meta.dir, '..', '..', '..')
  const read = (path: string) => JSON.parse(readFileSync(join(root, path), 'utf8'))
  const plugin = read('plugins/encantis/.claude-plugin/plugin.json')
  const servers = Object.values(plugin.lspServers) as { command: string; args: string[]; extensionToLanguage: Record<string, string> }[]
  expect(servers).toHaveLength(1)
  const [server] = servers
  expect(server.command).toBe(Object.keys(read('packages/cli/package.json').bin)[0])
  expect(server.args).toEqual(['lsp'])
  const languages = read('packages/extension/package.json').contributes.languages as { id: string; extensions?: string[] }[]
  const encantis = languages.find((l) => l.extensions?.includes('.ents'))
  expect(encantis).toBeDefined()
  expect(server.extensionToLanguage).toEqual({ '.ents': encantis?.id ?? '' })
  // The marketplace lists it where it is
  const listed = read('.claude-plugin/marketplace.json').plugins.find((p: { name: string }) => p.name === plugin.name)
  expect(listed?.source).toBe('./plugins/encantis')
})

// file:line:name finds the name where it is a whole word of code: not inside
// a longer name, a comment or a string.
describe('a query by name', () => {
  const SOURCE = `data marks = mut [0:i32; 4]

func size(n: i32) -> i32 => n + 1

export func main(s: i32) -> i32 {
  let t = 1  // size
  return size(s) + t + -s + (marks[0] ?? 0)
}

func join(x_n: i32, n: i32) -> i32 => x_n-n

export func greet(who: []u8) -> [][]u8 => &["hello // ' ", who]
`
  async function hoverAt(at: string) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
    try {
      const file = join(dir, 'names.ents')
      await writeFile(file, SOURCE)
      const run = Bun.spawnSync([process.execPath, CLI, 'hover', `${file}:${at}`])
      return (run.stdout.toString() + run.stderr.toString()).replace(`${file}`, 'names.ents')
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('not the letters of a longer name', async () => {
    expect(await hoverAt('3:n')).toBe('local n: i32\n')
    expect(await hoverAt('7:s')).toBe('local s: i32\n')
  })

  test('not a word of a comment', async () => {
    expect(await hoverAt('6:size')).toBe("'size' not found on line 6 of names.ents\n")
    expect(await hoverAt('6:17')).toBe('No info\n')
  })

  test('a data block is data', async () => {
    expect(await hoverAt('1:marks')).toBe('data marks: *mut [4]i32\n')
  })

  // The n at the end of x_n is part of that name; a - is no part of a name.
  test('not the end of a longer name', async () => {
    expect(await hoverAt('10:n')).toBe('local n: i32\n')
    expect(await hoverAt('10:x_n')).toBe('local x_n: i32\n')
  })

  // A string's text names nothing, and what follows it is code, even after a
  // // or a quote in the string.
  test('the code after a string, not its text', async () => {
    expect(await hoverAt('12:who')).toBe('local who: []u8\n')
    expect(await hoverAt('12:hello')).toBe("'hello' not found on line 12 of names.ents\n")
  })
})

// fmt -o writes the one file it formats there, or to stdout for -, and leaves
// the file as it is
test('fmt -o formats into the output', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
  try {
    const file = join(dir, 'f.ents')
    const source = 'func f(xs:[] ? []u8)->u32=>xs.len\n'
    await writeFile(file, source)
    const out = Bun.spawnSync([process.execPath, CLI, 'fmt', file, '-o', '-'])
    expect(out.stdout.toString()).toBe('func f(xs: []?[]u8) -> u32 => xs.len\n')
    const toFile = Bun.spawnSync([process.execPath, CLI, 'fmt', file, '-o', join(dir, 'out.ents')])
    expect(toFile.exitCode).toBe(0)
    expect(readFileSync(join(dir, 'out.ents'), 'utf8')).toBe('func f(xs: []?[]u8) -> u32 => xs.len\n')
    expect(readFileSync(file, 'utf8')).toBe(source)
  } finally {
    await rm(dir, { recursive: true })
  }
})

// Runs `encantis <args>` with each file written to a fresh directory
async function inDir(files: Record<string, string>, ...args: string[]) {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
  try {
    for (const [name, text] of Object.entries(files)) await writeFile(join(dir, name), text)
    const run = Bun.spawnSync([process.execPath, CLI, ...args], { cwd: dir, timeout: 60000 })
    return { exitCode: run.exitCode, stdout: run.stdout.toString(), stderr: run.stderr.toString() }
  } finally {
    await rm(dir, { recursive: true })
  }
}

// One file imported through two paths, one a symbolic link, is one module:
// its globals exist once (#279)
test('a file imported through a link is the module it links to', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-cli-'))
  try {
    await writeFile(join(dir, 'lib.ents'), 'export global g: u32 = 7\n')
    await symlink('lib.ents', join(dir, 'link.ents'))
    await writeFile(join(dir, 'main.ents'), 'import "./lib" "g" global g: u32\nimport "./link" "g" global g2: u32\nexport func bump() { g = g + 1 }\ntest "one file through two paths" {\n  bump()\n  assert g2 == 8\n}\n')
    const run = Bun.spawnSync([process.execPath, CLI, 'test', 'main.ents'], { cwd: dir, timeout: 60000 })
    expect(run.stdout.toString()).toContain('1 passed, 0 failed')
    expect(run.exitCode).toBe(0)
  } finally {
    await rm(dir, { recursive: true })
  }
})

// One test or one group by the name the report gives it (#749)
test('test --only runs the tests of a name, and no name that is wrong passes', async () => {
  const area = `global calls: u32 = 0
func area(w: u32, h: u32) -> u32 { calls += 1  return w * h }
test "a square" { assert area(3, 3) == 9 }
test "rectangles" {
  test "one row" { assert area(1, 9) == 9 }
  test "no rows" { assert area(0, 9) == 0 }
}
test "rectangles too" { assert true }
test "the third" { assert calls == 3 }
test "-x: a \\"name\\"" { assert true }
`
  const files = { 'area.ents': area, 'other.ents': 'test "a square" { assert true }\ntest "of its own" { assert true }\n', 'wrong.ents': 'func f() -> u32 => true\ntest "refused" {}\n' }
  const only = (...args: string[]) => inDir(files, 'test', ...args)
  const passed = (...titles: string[]) => ({ exitCode: 0, stderr: '', stdout: `${titles.map((t) => `  pass: ${t}\n`).join('')}\n${titles.length} passed, 0 failed\n` })
  const ROWS = ['rectangles > one row', 'rectangles > no rows']
  expect(await only('area.ents')).toEqual(passed('a square', ...ROWS, 'rectangles too', 'the third', '-x: a "name"'))
  expect(await only('area.ents', '--only', 'a square')).toEqual(passed('a square'))
  expect(await only('--only', 'rectangles > no rows', 'area.ents')).toEqual(passed('rectangles > no rows'))
  // a group's is of its tests, and of no test whose name only begins so
  expect(await only('area.ents', '--only', 'rectangles')).toEqual(passed(...ROWS))
  expect(await only('area.ents', '--only', '-x: a "name"')).toEqual(passed('-x: a "name"'))
  expect(await only('area.ents', '--only', 'rectangles > one row', '--only', 'a square')).toEqual(passed('a square', ROWS[0]))
  // The tests that run share the instance, which no other has changed
  expect(await only('area.ents', '--only', 'the third')).toEqual({ exitCode: 1, stderr: '', stdout: '  FAIL: the third\n         area.ents:9: test "the third" { assert calls == 3 }\n\n0 passed, 1 failed\n' })
  const json = await only('area.ents', '--only', 'rectangles', '--json')
  expect(JSON.parse(json.stdout.trimEnd().split('\n').at(-1) as string)).toEqual({ passed: 2, failed: 0, results: ROWS.map((name) => ({ file: 'area.ents', name, pass: true })) })
  // Of several files, those that have one: what is wrong in the others is not said
  expect(await only('area.ents', 'other.ents', 'wrong.ents', '--only', 'of its own')).toEqual(passed('of its own'))
  expect(await only('.', '--only', 'a square')).toEqual(passed('a square', 'a square'))
  expect((await only('wrong.ents', '--only', 'refused')).stderr).toEndWith('wrong.ents:1:20: cannot assign bool to u32\n')

  const none = (name: string, ...near: string[]) => ({ exitCode: 1, stdout: '', stderr: `Error: no test is named '${name}'${near.length > 0 ? `. Near it:\n${near.map((t) => `  ${t}\n`).join('')}` : ': without --only, every test is run and listed\n'}` })
  expect(await only('area.ents', '--only', 'a sqare')).toEqual(none('a sqare', 'a square'))
  expect(await only('area.ents', '--only', 'one rows')).toEqual(none('one rows', ...ROWS))
  expect(await only('area.ents', '--only', 'Rectangles')).toEqual(none('Rectangles', 'rectangles', ...ROWS, 'rectangles too'))
  expect(await only('area.ents', '--only', 'nothing like any of them')).toEqual(none('nothing like any of them'))
  expect(await only('area.ents', '--only', '')).toEqual(none(''))
  // also beside one that is right, which runs
  const beside = await only('area.ents', '--only', 'a square', '--only', 'a sqare')
  expect(beside).toEqual({ ...passed('a square'), ...none('a sqare', 'a square'), stdout: passed('a square').stdout })
  // A file that does not parse says why
  const broken = await inDir({ 'b.ents': 'test "t" { ( }\n' }, 'test', 'b.ents', '--only', 't')
  expect(broken.exitCode).toBe(1)
  expect(broken.stderr).toContain('b.ents: Line 1, col 14')
  expect(await only('area.ents', '--only')).toEqual({ exitCode: 1, stdout: '', stderr: "Error: --only requires a test's name\n" })
  expect((await inDir(files, 'check', 'area.ents', '--only', 'x')).stderr).toBe('Error: --only is for test\n')
}, 60_000)

// A misspelt flag was left out without a word, and the build was not the one
// asked for
test('a flag there is none of is refused, with the nearest one', async () => {
  const files = { 'a.ents': 'export func f() -> u32 => 1\n' }
  for (const [flag, hint, command] of [
    ['--source-maps', 'did you mean --source-map?', 'wasm'],
    ['--source-map=x', 'did you mean --source-map?', 'wasm'],
    ['--relase', 'did you mean --release?', 'wasm'],
    ['--checks=bounds', 'did you mean --checks bounds?', 'lib'],
    ['--chekc', 'did you mean --check?', 'fmt'],
    ['-x', 'encantis --help lists them', 'check'],
    ['--nothing-like-it', 'encantis --help lists them', 'test'],
  ]) {
    for (const args of [['a.ents', flag], [flag, 'a.ents']]) {
      const run = await inDir(files, command, ...args)
      expect(run).toEqual({ exitCode: 1, stdout: '', stderr: `Error: there is no flag ${flag}: ${hint}\n` })
    }
  }
  expect((await inDir(files, 'fmt', '--check', 'a.ents')).exitCode).toBe(0)
  // What follows run's file is the program's
  const ran = await inDir({ 'r.ents': 'export memory\nexport "_start" func main() {}\n' }, 'run', 'r.ents', '--source-maps')
  expect(ran).toEqual({ exitCode: 0, stdout: '', stderr: '' })
}, 60_000)

// A test that traps says why (#62)
test('a test that traps prints the trap', async () => {
  const run = await inDir({ 't.ents': 'export func g(a: i32) -> i32 {\n  let z = 0\n  return a / z\n}\n\ntest "t" { assert g(1) == 0 }\n' }, 'test', 't.ents', '--json')
  expect(run.exitCode).toBe(1)
  expect(run.stdout).toContain('  FAIL: t\n         RuntimeError: Division by zero\n')
  expect(run.stdout).toContain('"error":"RuntimeError: Division by zero"')
})

// An assert of another module's inline function, put in at a test's call,
// is reported where it is written (#630 review), and one of the module's own
// inline generic at its generic's text
test("a failed assert of an inline function says the file and line it is in", async () => {
  const files = {
    'v.ents': 'export inline func verify(x: i32) {\n  assert x > 0\n}\n',
    'm.ents': 'import "./v" ("verify" func verify(x: i32))\ninline func both(comptime T: int, x: T) {\n  assert x > 0\n}\ntest "bad" { verify(0) }\ntest "own" { both(0:u8) }\n',
  }
  const run = await inDir(files, 'test', 'm.ents')
  expect(run.exitCode).toBe(1)
  expect(run.stdout).toContain('  FAIL: bad\n         v.ents:2: assert x > 0\n')
  expect(run.stdout).toContain('  FAIL: own\n         m.ents:3: assert x > 0\n')
})

// Warnings go to stderr and do not fail the command (#64)
test('check, compile, wasm and test print warnings', async () => {
  const source = 'func unused() -> u32 => 1\nfunc max(a: u32, b: u32) -> u32 => a\n\nexport func f() -> u32 => max(1, 2)\ntest "t" { assert f() == 1 }\n'
  for (const args of [['check'], ['compile'], ['wasm', '-o', 'w.wasm'], ['test']]) {
    const run = await inDir({ 'w.ents': source }, args[0], 'w.ents', ...args.slice(1))
    expect(run.exitCode).toBe(0)
    expect(run.stderr).toContain("w.ents:1:1: warning: 'unused' is never used\n")
    expect(run.stderr).toContain("w.ents:2:1: warning: 'max' replaces the builtin max in this module\n")
  }
})

// compile and wasm leave the tests out, and what only they use is used (#521)
test('a declaration only tests use has no warning, in an imported module too', async () => {
  const files = {
    'lib.ents': 'export func used(a: u32) -> u32 => a\nfunc tested(a: u32) -> u32 => a + 2\ndata onlytest = [1:u8, 2]\nfunc unused() -> u32 => 1\ntest "t" { assert tested(1) == 3 && onlytest[0] == 1 }\n',
    'main.ents': 'import "./lib" "used" func used(a: u32) -> u32\nexport func f() -> u32 => used(1)\n',
  }
  for (const args of [['check'], ['compile'], ['wasm', '-o', 'w.wasm']]) {
    const run = await inDir(files, args[0], 'main.ents', ...args.slice(1))
    expect(run.exitCode).toBe(0)
    expect(run.stderr.split('\n').filter((line) => line.includes('warning')).map((line) => line.replace(/^.*[\\/]/, ''))).toEqual(["lib.ents:4:1: warning: 'unused' is never used"])
  }
})

// run says what WASI needs of a module it cannot run (#109)
test('run refuses a module without _start or its memory, and tells a trap', async () => {
  const noStart = await inDir({ 'a.ents': 'export memory\nexport func main() {}\n' }, 'run', 'a.ents')
  expect(noStart.exitCode).toBe(1)
  expect(noStart.stderr).toBe('Error: a.ents exports no _start function to run: write export "_start" func main()\n')
  const noMemory = await inDir({ 'b.ents': 'export "_start" func main() {}\n' }, 'run', 'b.ents')
  expect(noMemory.exitCode).toBe(1)
  expect(noMemory.stderr).toBe('Error: b.ents does not export its memory as "memory", which WASI reads: write export memory\n')
  const traps = await inDir({ 'c.ents': 'export memory\nglobal z: i32 = 0\nexport "_start" func main() { z = 1 / z }\n' }, 'run', 'c.ents')
  expect(traps.exitCode).toBe(1)
  expect(traps.stderr).toBe('Error: c.ents trapped: RuntimeError: Division by zero\n')
})

// --check-host checks what the host gives where it comes in; without it the
// host is trusted, and the module is as it was
test('--check-host in compile, wasm, test and run', async () => {
  const source = 'export memory\ndata six = [1:u32, 2, 3, 4, 5, 6]\nexport func at(i: u32#6) -> u32 => six[i]\nexport "_start" func main() {}\ntest "t" { assert at(5) == 6 }\n'
  const plain = await inDir({ 'h.ents': source }, 'compile', 'h.ents')
  expect(plain.stdout).toContain('(export "at" (func $at))')
  expect(plain.stdout).not.toContain('%entry')
  const checked = await inDir({ 'h.ents': source }, 'compile', 'h.ents', '--check-host')
  expect(checked.stdout).toContain('(export "at" (func $at%entry))')
  expect(checked.stdout).toContain('(if (i32.gt_u (local.get 0) (i32.const 5)) (then (unreachable)))')
  const wasm = await inDir({ 'h.ents': source }, 'wasm', 'h.ents', '--check-host', '-o', 'h.wasm')
  expect(wasm.exitCode).toBe(0)
  const tested = await inDir({ 'h.ents': source }, 'test', '--check-host', 'h.ents')
  expect(tested.stdout).toContain('1 passed, 0 failed')
  // run: the flag before the file is the compiler's; what follows the file is the program's
  const ran = await inDir({ 'h.ents': source }, 'run', '--check-host', 'h.ents', '--check-host')
  expect(ran.exitCode).toBe(0)
})

// run: a --help after the file is the program's, as every argument after it
// is; the program here exits with its argument count (#617)
test('run gives a --help after the file to the program', async () => {
  const source = `import "wasi_snapshot_preview1" (
  "args_sizes_get" func args_sizes_get(count: *mut u32, size: *mut u32) -> u32
  "proc_exit" func proc_exit(code: u32)
)
export memory
data cells = mut [0:u32; 2]
export "_start" func main() {
  let _ = args_sizes_get(&cells[0], &cells[1])
  proc_exit(cells[0])
}
`
  const ran = await inDir({ 'a.ents': source }, 'run', 'a.ents', 'x', '--help')
  expect(ran.stdout).not.toContain('Usage:')
  expect(ran.exitCode).toBe(3)
  const help = await inDir({ 'a.ents': source }, 'run', '--help', 'a.ents')
  expect(help.stdout).toContain('Usage:')
  expect(help.exitCode).toBe(0)
})
