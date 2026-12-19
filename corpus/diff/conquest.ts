// Conquest's core in two builds, which must leave the same board after every
// call: in games the computer plays, each call its engine makes goes to both,
// and each board it sends is also given to the other exports in every mode.
//
//   cd <conquest> && bun conquest.ts <shipped folder> <built folder>

import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const gamesEach = 2 // of each configuration below
const spreads = 2000
const size = 16384 // words of the shared buffer

interface Core {
  memory: WebAssembly.Memory
  buffer(): number
  [operation: string]: any
}

function load(folder: string): Core {
  const module = new WebAssembly.Module(readFileSync(join(folder, 'core.wasm')))
  return new WebAssembly.Instance(module).exports as unknown as Core
}

const [shipped, built] = process.argv.slice(2, 4).map(load)
const words = new Int32Array(shipped.memory.buffer, shipped.buffer(), size)
const other = new Int32Array(built.memory.buffer, built.buffer(), size)
let calls = 0
let differences = 0

function both(operation: string) {
  other.set(words)
  shipped[operation]()
  built[operation]()
  calls++
  let at = 0
  while (at < size && words[at] === other[at]) at++
  if (at === size) return
  if (++differences <= 20) console.log(`${operation}: word ${at} is ${words[at]} shipped, ${other[at]} built`)
}

// The board the engine sent, given to the other exports, and put back.
function extras() {
  const board = words.slice()
  const on = (operation: string, change: () => void) => {
    change()
    both(operation)
    words.set(board)
  }
  on('describe', () => {})
  on('assess', () => {})
  for (let mode = 0; mode <= 3; mode++) on('fleet', () => words.fill(mode, 14, 15))
  for (const seed of [board[9], 12345, -7, 0x7fffffff]) {
    on('polish', () => {
      // It reads kinds as resources, 0 to 5, and words 2 to 8 as the order of the draft
      for (let t = 0; t < words[0]; t++) words[33 + 12 * t] = Math.abs(words[33 + 12 * t]) % 6
      for (let i = 0; i < words[1]; i++) words[2 + i] = i
      words[9] = seed
      words[14] = (seed >>> 3) % 6
    })
  }
  for (const depth of [1, 2, 3]) {
    on('plan', () => {
      words[23] = depth
      words[11] = depth & 1
    })
    on('value_plan', () => {
      words[23] = depth
      words.set([10 + depth * 7, depth & 1, (depth >> 1) & 1], 16256)
      for (let i = 0; i < 16; i++) words[16240 + i] = ((i * 7919 + depth * 104729) % 20000) - 10000
    })
  }
}

// The engine makes its core when it is loaded: it is given both, as one.
const core: Record<string, unknown> = { memory: shipped.memory, buffer: () => shipped.buffer() }
for (const operation of ['plan', 'value_plan', 'fleet', 'assess', 'describe']) {
  core[operation] = () => {
    if (operation !== 'assess' && operation !== 'describe') extras()
    both(operation)
  }
}
const Instance = WebAssembly.Instance
;(WebAssembly as any).Instance = function () {
  return { exports: core }
}
const { actors, createGame, defaultSettings, tryApply } = await import(resolve('src/engine/rules.ts'))
const { chooseAction } = await import(resolve('src/engine/ai.ts'))
WebAssembly.Instance = Instance

const configurations: [settings: object, players: number][] = [
  [{ level: 1, chance: 'low' }, 2],
  [{ level: 2, chance: 'medium' }, 3],
  [{ level: 3, chance: 'high' }, 4],
  [{ level: 4, chance: 'medium', selection: 'deal', map: { kind: 'random', size: 'large', water: 'high' } }, 5],
  [{ level: 4, chance: 'high', citiesToWin: 0, map: { kind: 'random', size: 'medium', water: 'medium' } }, 6],
  [{ level: 3, chance: 'medium', map: { kind: 'classic', size: 'medium', water: 'medium' } }, 4],
  [{ level: 4, chance: 'low', selection: 'deal', map: { kind: 'random', size: 'small', water: 'low' } }, 7],
]
const personalities = ['balanced', 'builder', 'rival']
let steps = 0
for (const [c, [settings, players]] of configurations.entries()) {
  for (let game = 0; game < gamesEach; game++) {
    const setup = Array.from({ length: players }, (_, i) => ({
      name: `P${i}`,
      color: i,
      ai: true,
      aiDepth: ((i + game + c) % 3) + 1,
      personality: personalities[(i * 2 + game) % 3],
    }))
    let state = createGame({ ...defaultSettings(), ...settings, seed: `S${c}-${game}` }, setup)
    for (let acted = true; acted && state.phase !== 'over' && state.year <= 80; ) {
      acted = false
      for (const player of actors(state)) {
        const action = chooseAction(state, player)
        if (!action) continue
        const applied = tryApply(state, action)
        if (applied.error) throw new Error(applied.error)
        state = applied.state
        acted = true
        steps++
        break
      }
    }
  }
}

// `spread` makes the map, with no board: grids of cells at random.
let seed = 1
const random = (n: number) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0
  return (seed >>> 8) % n
}
for (let k = 0; k < spreads; k++) {
  const width = 4 + random(40)
  const count = 1 + random(120)
  words.fill(0)
  words.set([count, width, 1 + random(Math.min(count, 12))])
  words[9] = random(0x7fffffff) - (k & 1 ? 0x40000000 : 0)
  for (let i = 0; i < count; i++) words[32 + i] = random(width * (4 + random(40)))
  both('spread')
}

const games = configurations.length * gamesEach
console.log(`${games} games of ${steps} steps and ${spreads} spreads: ${calls} calls, ${differences} differences`)
if (calls === 0 || differences > 0) process.exit(1)
