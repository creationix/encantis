// The games that use Encantis, built and tested with this checkout's compiler
// (corpus/README.md).
//
//   bun run corpus                    every game
//   bun run corpus conquest           the games named
//   bun run corpus --update           and set the size baselines to what was built
//   bun run corpus --jobs 2           run at most 2 processes at once
//
// Prints Markdown on stdout and progress on stderr. Exits 1 when a game does
// not build, or a test or a comparison of it fails; never for a size.

import { existsSync } from 'node:fs'
import { cp, mkdir, mkdtemp, readdir, readFile, rename, rm, writeFile } from 'node:fs/promises'
import { availableParallelism, homedir, tmpdir } from 'node:os'
import { basename, delimiter, dirname, join, resolve } from 'node:path'

interface Pin {
  commit: string
  encantis: string // the release this source was written for, and shipped with
  breaks?: string // the breaking change that stops it from compiling: it is not built
}

interface Module {
  name: string
  source: string
  output: string // where the game keeps its build: a .wasm, or a .js that exports it in base64
  baseline: Record<Which, number> // release build, in bytes
}

interface Game {
  name: string
  repo: string
  previous: Pin
  current: Pin
  files: string[] // what is checked out, as sparse-checkout patterns
  modules: Module[]
  tests: string // the folder of the sources, whose inline tests are run
  harness: string[] // shell commands, run in the game's folder once its modules are built
  diff: string // the script in corpus/diff that compares the shipped modules with the built
}

const pins = ['previous', 'current'] as const
type Which = (typeof pins)[number]

const root = resolve(import.meta.dir, '..')
const corpusPath = join(import.meta.dir, 'corpus.json')
const cli = join(root, 'packages/cli/src/cli.ts')
const cache = resolve(process.env.CORPUS_CACHE || join(homedir(), '.cache/encantis-corpus'))

// === Arguments ===

const names: string[] = []
let update = false
let jobs = Math.min(4, availableParallelism())
const args = process.argv.slice(2)
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--update') update = true
  else if (args[i] === '--jobs') jobs = Number(args[++i])
  else names.push(args[i])
}
const corpus: { games: Game[] } = JSON.parse(await readFile(corpusPath, 'utf8'))
const unknown = names.find((name) => !corpus.games.some((game) => game.name === name))
if (unknown !== undefined || !(jobs >= 1)) {
  console.error(`Usage: bun run corpus [--update] [--jobs <n>] [${corpus.games.map((game) => game.name).join('|')}]...`)
  process.exit(1)
}
const games = corpus.games.filter((game) => names.length === 0 || names.includes(game.name))

// === Processes, at most `jobs` at once ===

// (with this repository's wasm-opt, as `bun run` has it, however this is run)
const env = { ...process.env, PATH: [join(root, 'node_modules/.bin'), process.env.PATH].join(delimiter) }
let running = 0
const waiting: (() => void)[] = []

// Runs a command, and gives all that it printed. Throws that if it fails.
async function run(cwd: string, command: string[]): Promise<string> {
  if (running >= jobs) await new Promise<void>((done) => waiting.push(done))
  else running++
  try {
    const child = Bun.spawn(command, { cwd, env, stdin: 'ignore', stdout: 'pipe', stderr: 'pipe' })
    const [out, err, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ])
    if (code !== 0) throw new Error(`${err}${out}`.trim() || `exit code ${code}`)
    return out + err
  } finally {
    const next = waiting.shift()
    if (next) next()
    else running--
  }
}

// === One pin of a game ===

interface Failure {
  where: string
  error: string
}

interface Result {
  shipped: Map<string, number> // each module's size, as the game's commit has it
  sizes: Map<string, number> // each module's release build by this compiler
  failures: Failure[]
}

// Copies the game at a commit to dir. The cache keeps it as it was fetched: it
// gets there whole, by a rename, and nothing is run or written in it, so runs
// share it, and one that is killed leaves nothing in the way of the next.
async function checkout(game: Game, commit: string, dir: string): Promise<void> {
  const kept = join(cache, game.name, `${commit}-${Bun.hash(game.files.join('\n')).toString(16)}`)
  if (!existsSync(kept)) {
    await mkdir(join(cache, game.name), { recursive: true })
    const fetched = await mkdtemp(join(cache, game.name, 'fetching-'))
    const git = (...rest: string[]) => run(fetched, ['git', ...rest])
    await git('init', '-q')
    await git('config', 'remote.origin.url', `https://github.com/${game.repo}`)
    // Only the files that are checked out are fetched (the filter): a game's art is large
    await git('config', 'remote.origin.promisor', 'true')
    await git('sparse-checkout', 'set', '--no-cone', ...game.files)
    await git('fetch', '-q', '--depth', '1', '--filter=blob:none', 'origin', commit)
    await git('checkout', '-q', '--detach', commit)
    await rename(fetched, kept).catch(async (error) => {
      if (!existsSync(kept)) throw error
      await rm(fetched, { recursive: true }) // another run was first
    })
  }
  await cp(kept, dir, { recursive: true, verbatimSymlinks: true })
}

async function readModule(path: string): Promise<Uint8Array> {
  if (!path.endsWith('.js')) return readFile(path)
  const base64 = /"([A-Za-z0-9+/]+=*)"/.exec(await readFile(path, 'utf8'))
  if (!base64) throw new Error(`no module in base64 in ${path}`)
  return Buffer.from(base64[1], 'base64')
}

function writeModule(path: string, wasm: Uint8Array): Promise<void> {
  if (!path.endsWith('.js')) return writeFile(path, wasm)
  return writeFile(path, `export default "${Buffer.from(wasm).toString('base64')}";\n`)
}

async function runPin(game: Game, { commit, breaks }: Pin): Promise<Result> {
  const which = pins.filter((pin) => game[pin].commit === commit).join(' and ')
  const result: Result = { shipped: new Map(), sizes: new Map(), failures: [] }
  const step = async (what: string, work: () => Promise<unknown>): Promise<boolean> => {
    const where = `${game.name}, ${which} source (${commit.slice(0, 7)}): ${what}`
    try {
      await work()
      console.error(`ok    ${where}`)
      return true
    } catch (error) {
      console.error(`FAIL  ${where}`)
      result.failures.push({ where, error: error instanceof Error ? error.message : String(error) })
      return false
    }
  }

  const dir = join(work, game.name, commit)
  const builds = `${dir}.builds`
  const built = (kind: string, module: Module) => join(builds, kind, `${module.name}.wasm`)
  const tests: string[] = []
  const ready = await step('checkout', async () => {
    await checkout(game, commit, dir)
    for (const kind of ['shipped', 'default', 'release']) await mkdir(join(builds, kind), { recursive: true })
    for (const module of game.modules) {
      const wasm = await readModule(join(dir, module.output))
      result.shipped.set(module.name, wasm.length)
      await writeFile(built('shipped', module), wasm)
    }
    for (const name of (await readdir(join(dir, game.tests), { recursive: true })).sort()) {
      if (!name.endsWith('.ents')) continue
      const file = join(game.tests, name)
      if (/^test /m.test(await readFile(join(dir, file), 'utf8'))) tests.push(file)
    }
    if (tests.length === 0) throw new Error(`no inline tests in ${game.tests}`)
    if (game.modules.length === 0 || game.harness.length === 0) throw new Error('no modules, or no harness')
  })
  if (!ready) return result
  if (breaks) return result

  // Each command runs where the source is, as in the game's own build script
  const encantis = (file: string, command: string, ...options: string[]) =>
    run(dirname(join(dir, file)), [process.execPath, cli, command, basename(file), ...options])

  const compiles = await Promise.all(
    game.modules.flatMap((module) => [
      step(`default build of ${module.name}`, () => encantis(module.source, 'wasm', '-o', built('default', module))),
      step(`release build of ${module.name}`, async () => {
        await encantis(module.source, 'wasm', '--release', '-o', built('release', module))
        result.sizes.set(module.name, (await readFile(built('release', module))).length)
      }),
    ]),
  )

  await Promise.all(tests.map((file) => step(`inline tests of ${basename(file)}`, () => encantis(file, 'test'))))

  // What the game does with what was built: without all of its modules, nothing
  if (!compiles.every(Boolean)) return result
  const kinds = ['default', 'release']
  const comparisons = kinds.map((kind) =>
    step(`${kind} build against the shipped one, corpus/diff/${game.diff}`, async () => {
      const script = join(import.meta.dir, 'diff', game.diff)
      const out = await run(dir, [process.execPath, script, join(builds, 'shipped'), join(builds, kind)])
      console.error(`      ${out.trim()}`)
    }),
  )
  for (const kind of kinds) {
    for (const module of game.modules) await writeModule(join(dir, module.output), await readFile(built(kind, module)))
    for (const command of game.harness) {
      await step(`${kind} build, \`${command}\``, () => run(dir, ['bash', '-o', 'pipefail', '-c', command]))
    }
  }
  await Promise.all(comparisons)
  return result
}

// === Report ===

const bytes = (n: number | undefined) => (n === undefined ? 'failed' : n.toLocaleString('en-US'))
const change = (n: number) => (n === 0 ? '0' : `${n > 0 ? '+' : '−'}${Math.abs(n).toLocaleString('en-US')}`)
const sum = (values: (number | undefined)[]) =>
  values.reduce<number | undefined>((a, b) => (a === undefined || b === undefined ? undefined : a + b), 0)

const work = await mkdtemp(join(tmpdir(), 'encantis-corpus-')) // this run's own copies and builds
const results = await Promise.all(
  games.map(async (game) => {
    const before = runPin(game, game.previous)
    const now = game.current.commit === game.previous.commit ? before : runPin(game, game.current)
    return { game, previous: await before, current: await now }
  }),
)
await rm(work, { recursive: true, force: true })

const lines = ['## Corpus: release sizes, in bytes', '']
const moved: string[] = []
for (const { game, previous, current } of results) {
  const short = (which: Which) => game[which].commit.slice(0, 7)
  const cell = (which: Which, size: number | undefined) =>
    game[which].breaks ? `breaks: ${game[which].breaks}` : bytes(size)
  lines.push(
    `### ${game.name}`,
    '',
    `| Module | Shipped with ${game.previous.encantis} | Previous source (\`${short('previous')}\`), this compiler | Current source (\`${short('current')}\`), this compiler | Baseline | Change |`,
    '|---|---:|---:|---:|---:|---:|',
  )
  const row = (name: string, modules: Module[]) => {
    const before = sum(modules.map((module) => previous.sizes.get(module.name)))
    const now = sum(modules.map((module) => current.sizes.get(module.name)))
    const baseline = sum(modules.map((module) => module.baseline.current))!
    const shipped = sum(modules.map((module) => previous.shipped.get(module.name)))
    const delta = now === undefined ? '' : change(now - baseline)
    lines.push(
      `| ${[name, bytes(shipped), cell('previous', before), cell('current', now), bytes(baseline), delta].join(' | ')} |`,
    )
  }
  for (const module of game.modules) row(module.name, [module])
  if (game.modules.length > 1) row('**total**', game.modules)
  lines.push('')
  for (const module of game.modules) {
    for (const which of pins) {
      const size = (which === 'previous' ? previous : current).sizes.get(module.name)
      const baseline = module.baseline[which]
      if (size === undefined) continue
      if (size !== baseline) {
        moved.push(
          `- ${game.name} ${module.name}, ${which} source: ${bytes(baseline)} → ${bytes(size)} (${change(size - baseline)})`,
        )
      }
      module.baseline[which] = size
    }
  }
}
lines.push(moved.length > 0 ? '**Changed from the baselines:**' : 'No module changed from its baselines.', '')
if (moved.length > 0) lines.push(...moved, '')

const failures = results.flatMap(({ previous, current }) => [...new Set([...previous.failures, ...current.failures])])
if (failures.length === 0) {
  lines.push('Every build, test and comparison passed.')
} else {
  lines.push('## Failures', '')
  for (const { where, error } of failures) {
    const all = error.split('\n')
    // (a compiler's error is at the start, a test's summary at the end)
    const shown = all.length > 40 ? [...all.slice(0, 20), '…', ...all.slice(-20)] : all
    lines.push(`**${where}**`, '', '````', ...shown, '````', '')
  }
}
console.log(lines.join('\n'))

if (failures.length > 0) process.exit(1)
if (update) {
  await writeFile(corpusPath, `${JSON.stringify(corpus, null, 2)}\n`)
  console.error(`The baselines in ${corpusPath} are these sizes.`)
}
