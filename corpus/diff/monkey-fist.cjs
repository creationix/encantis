// Monkey Fist's core in two builds, which must answer alike: the 120 levels of
// the Journey and levels of random settings are made by both, and the rules of
// play are asked of both along random plays of each.
//
//   cd <monkey-fist> && bun monkey-fist.cjs <shipped folder> <built folder>

const fs = require('node:fs')
const path = require('node:path')

const journey = 120
const customs = 300

const G = require(path.resolve('web/game-engine.js'))
globalThis.MFGame = G
const { wrap } = require(path.resolve('encantis/web/generator.js'))
const cores = process.argv.slice(2, 4).map((folder) => {
  const module = new WebAssembly.Module(fs.readFileSync(path.join(folder, 'core.wasm')))
  return wrap(new WebAssembly.Instance(module, {}).exports)
})

// mulberry32
function generator(seed) {
  let s = seed | 0
  return () => {
    s = (s + 0x6d2b79f5) | 0
    let t = Math.imul(s ^ (s >>> 15), 1 | s)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

// What is played in case n: a level of the Journey, or one of random settings.
function caseOf(n) {
  if (n < journey) return { options: { ...G.DEFAULT, index: n }, walk: 1000 + n, direct: false }
  const random = generator(n * 7919 + 17)
  const int = (a, b) => a + Math.floor(random() * (b - a + 1))
  const mirrors = random() < 0.5
  const springs = random() < 0.5
  const colossal = random() < 0.03
  const low = mirrors || springs ? 8 : 4
  const high = colossal ? 30 : 16
  const min = int(1, 100)
  const options = {
    kind: 'custom',
    grid: ['square', 'hex', 'mixed'][int(0, 2)],
    min,
    max: int(min, 100),
    width: int(low, high),
    height: int(low, high),
    count: int(1, 200),
    mirrors,
    springs,
    colossal,
    seed: Array.from({ length: int(1, 12) }, () => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'[int(0, 35)]).join(''),
  }
  options.index = int(0, options.count - 1)
  return { options, walk: int(1, 1e9), direct: random() < 0.25 }
}

// Every answer of a core for a case, by what was asked. What it throws is an answer.
function answers(core, n) {
  const { options, walk, direct } = caseOf(n)
  const R = core.rules
  const out = {}
  const ask = (what, answer) => {
    try {
      out[what] = answer()
    } catch (error) {
      out[what] = `throws ${error.message}`
    }
  }
  ask('board', () => {
    if (!direct) return core.generate(options)
    const { grid, W, H, difficulty, seed } = G.spec(options, options.index)
    const { mirrors, springs, colossal } = options
    return core.generateSpec({ grid, W, H, difficulty, seed, mirrors, springs, requireSlide: n % 2 === 0, colossal })
  })
  const b = out.board
  if (!b || typeof b === 'string') return out
  ask('measure', () => core.measure(options.seed, 12))
  ask('target', () => [core.targetChallenge(options.min), core.winCeiling(options.max)])
  ask('replay', () => R.replay(b, b.plan))
  ask('frozenRopes', () => R.frozenRopes(b))
  ask('allFree', () => R.allFree(b, b.ropes))
  ask('knotted', () => R.knotted(b, b.ropes))
  ask('guide', () => R.guide(b, b.ropes, b.plan.slice(0, 2)))
  ask('wander', () => R.wander(b, b.ropes, [], walk, 40))
  ask('reachableFeatures', () => R.reachableFeatures(b, b.ropes, 1500))
  ask('a random play', () => {
    const random = generator(walk)
    const log = []
    let paths = b.ropes
    for (let step = 0; step < 40; step++) {
      const left = paths.flatMap((rope, i) => (rope ? [i] : []))
      if (left.length === 0) break
      const i = left[Math.floor(random() * left.length)]
      const move = R.tap(b, paths, i)
      log.push([i, move && [move.event, move.distance, move.route]])
      if (move) paths = move.paths
      if (step % 8 === 7) {
        log.push(R.knotted(b, paths), R.allFree(b, paths), R.frozenRopes(b, paths), R.guide(b, paths).solved)
      }
    }
    log.push(paths)
    return log
  })
  ask('a play by the guide', () => {
    const log = []
    let paths = b.ropes
    for (let step = 0; step < 80; step++) {
      const { solved, nodes, moves } = R.guide(b, paths)
      log.push([solved, nodes, moves])
      const move = moves.length > 0 && R.tap(b, paths, moves[0])
      if (!move) break
      log.push(move.route)
      paths = move.paths
    }
    return log
  })
  return out
}

let boards = 0
let differences = 0
for (let n = 0; n < journey + customs; n++) {
  const [shipped, built] = cores.map((core) => answers(core, n))
  if (shipped.board && typeof shipped.board !== 'string') boards++
  const differs = Object.keys({ ...shipped, ...built }).filter(
    (what) => JSON.stringify(shipped[what]) !== JSON.stringify(built[what]),
  )
  if (differs.length === 0) continue
  if (++differences <= 20) console.log(`case ${n} ${JSON.stringify(caseOf(n))}: ${differs.join(', ')}`)
}
console.log(`${journey + customs} cases, ${boards} with a board: ${differences} differences`)
if (boards === 0 || differences > 0) process.exit(1)
