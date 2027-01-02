// The programs of corpus/programs, held to a compiler's command
// (corpus/README.md): each must pass its tests and be formatted. One that has
// no test must build, as `encantis test` would not generate its code.
//
//   bun run corpus:programs                    every program, with this checkout's command
//   bun run corpus:programs fresh/big          those whose path has one of the words given
//   bun run corpus:programs --jobs 2           run at most 2 processes at once
//   bun run corpus:programs --ents target/release/ents
//                                              their tests, with the Rust compiler's command
//
// The programs that the Rust command is known to fail are in
// corpus/programs-rust.txt, each with why. One that fails and is not there
// fails the run. One that is there and passes is told, to be taken out.
// (Its formatter is held to the released one by `spec --format`, which reads
// these programs too, and knows where the two differ on purpose.)

import { mkdtemp, readdir, readFile, rm } from 'node:fs/promises'
import { availableParallelism, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dir, '..')
const programs = join(import.meta.dir, 'programs')
const known = join(import.meta.dir, 'programs-rust.txt')
const LIMIT = 120_000 // a program that runs longer has failed

const words: string[] = []
let ents: string | undefined
let jobs = Math.min(4, availableParallelism())
const args = process.argv.slice(2)
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--ents') ents = resolve(args[++i] ?? '')
  else if (args[i] === '--jobs') jobs = Number(args[++i])
  else words.push(args[i])
}
const files = (await readdir(programs, { recursive: true }))
  .filter((file) => file.endsWith('.ents') && (words.length === 0 || words.some((word) => file.includes(word))))
  .sort()
if (files.length === 0 || !(jobs >= 1) || words.some((word) => word.startsWith('-'))) {
  console.error('Usage: bun run corpus:programs [--ents <command>] [--jobs <n>] [<part of a path>]...')
  process.exit(1)
}

const command = ents ? [ents] : ['bun', join(root, 'packages/cli/src/cli.ts')]

// What the command says where it fails, or nothing.
async function failure(...rest: string[]): Promise<string | undefined> {
  const options = { cwd: programs, stdin: 'ignore', stdout: 'pipe', stderr: 'pipe', timeout: LIMIT } as const
  const child = Bun.spawn([...command, ...rest], options)
  const [out, err, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ])
  if (code === 0) return undefined
  return `${err}${out}`.trim() || (child.signalCode ? `stopped by ${child.signalCode}` : `exit code ${code}`)
}

const listed = new Map<string, string>()
if (ents) {
  for (const line of (await readFile(known, 'utf8')).split('\n')) {
    const [file, why] = line.split('\t')
    if (line && !line.startsWith('#')) listed.set(file, why)
  }
}

let failed = 0
let excused = 0
const say = (what: string, error: string) => {
  failed++
  console.log(`FAIL ${what}\n${error.split('\n').slice(0, 12).join('\n')}\n`)
}
const builds = await mkdtemp(join(tmpdir(), 'corpus-programs-'))
const todo = [...files]
const worker = async () => {
  for (let file = todo.shift(); file; file = todo.shift()) {
    const tested = /^\s*test\b/m.test(await readFile(join(programs, file), 'utf8'))
    const out = join(builds, `${file.replaceAll('/', '_')}.wasm`)
    const error = await (tested ? failure('test', file) : failure('wasm', file, '-o', out))
    if (error === undefined && listed.has(file)) console.log(`${file} passes: take it out of corpus/programs-rust.txt\n`)
    else if (error !== undefined && listed.has(file)) excused++
    else if (error !== undefined) say(file, error)
  }
}
await Promise.all(Array.from({ length: jobs }, worker))
await rm(builds, { recursive: true })
if (!ents) {
  const error = await failure('fmt', '--check', ...files)
  if (error !== undefined) say('fmt --check', error)
}
console.log(`${files.length} programs: ${failed} failures${ents ? `, and ${excused} that are known` : ''}`)
if (failed > 0) process.exit(1)
