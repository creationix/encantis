// Shattered Skies' three modules in two builds, which must give the same
// numbers, and the same vertices and colors: the terrain of random islands,
// every town building and random bridges, and the tactics of random boards.
//
//   bun shattered-skies.mjs <shipped folder> <built folder>

import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const rounds = 1000 // of each module
const folders = process.argv.slice(2, 4)

let seed = 12345
const random = () => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0
  return seed / 4294967296
}
const int = (n) => Math.floor(random() * n)
const real = (a, b) => a + random() * (b - a)

let checks = 0
let differences = 0
function check(what, shipped, built) {
  checks++
  if (Object.is(shipped, built)) return
  if (++differences <= 20) console.log(`${what}: ${shipped} shipped, ${built} built`)
}

// Both builds of a module: call() gives the shipped one's result, where both
// do the same, and same() compares what they wrote.
function load(name) {
  const [shipped, built] = folders.map((folder) => {
    const module = new WebAssembly.Module(readFileSync(join(folder, `${name}.wasm`)))
    return new WebAssembly.Instance(module, { math: Math }).exports
  })
  const answer = (core, export_, args) => {
    try {
      return core[export_](...args)
    } catch (error) {
      return `traps: ${error.message}`
    }
  }
  const call = (export_, ...args) => {
    const result = answer(shipped, export_, args)
    check(`${name} ${export_}(${args.join(', ')})`, result, answer(built, export_, args))
    return result
  }
  const same = (export_, Type, length, offset = 0) => {
    const [a, b] = [shipped, built].map((core) => new Type(core.memory.buffer, core[export_]() + offset, length))
    const at = a.findIndex((value, i) => !Object.is(value, b[i]))
    check(`${name} ${export_}, ${Math.max(at, 0)} of ${length} from ${offset}`, a[at], b[at])
  }
  return { call, same }
}

const terrain = load('terrain')
for (let k = 0; k < rounds; k++) {
  const size = [real(-50, 50), real(-5, 5), real(-50, 50), real(2, 9), real(2, 9)]
  terrain.call('setup', int(2 ** 32), int(64), ...size, int(2), real(-4, 4))
  for (let i = 0; i < 8; i++) {
    const [x, z] = [real(-12, 12), real(-12, 12)]
    for (const export_ of ['stream', 'width']) terrain.call(export_, x)
    for (const export_ of ['frac', 'hills', 'height']) terrain.call(export_, x, z)
  }
  if (k % 4 !== 0) continue
  const n = 12 + 4 * int(19)
  terrain.call('generate', n, 6 + int(14))
  const [main, detail, tail] = ['main_size', 'detail_size', 'tail'].map((export_) => terrain.call(export_))
  for (const export_ of ['positions', 'colors']) {
    terrain.same(export_, Float32Array, main)
    terrain.same(export_, Float32Array, detail, tail * 4)
  }
  terrain.same('edge', Float64Array, 3 * n)
}

const town = load('town')
const faces = (count) => {
  if (typeof count !== 'number') return
  town.same('positions', Float32Array, count * 9)
  town.same('colors', Uint32Array, count)
}
for (let model = 0; model <= 11; model++) {
  for (let lots = 0; lots <= 7; lots++) faces(town.call('build', model, lots))
}
for (let k = 0; k < rounds; k++) {
  faces(town.call('span', real(1, 9), real(-2, 2), real(0, 1), 1 + int(20), 1 + int(5), k % 7 === 0 ? 1 : 0))
  town.call('profile', real(-2, 2), real(0, 1), real(0, 1))
}

const tactics = load('tactics')
for (let k = 0; k < rounds; k++) {
  const n = 2 + int(40)
  tactics.call('begin', n, int(6), 1 + int(2), int(2), int(2), int(2), int(2))
  for (let i = 0; i < n; i++) {
    const owner = [int(2), int(2), int(2)]
    tactics.call('island', i, 1 + int(12), int(3), real(0, 4), ...owner, real(0, 3), real(0, 3), int(2))
  }
  for (let i = 0; i < n * 3; i++) tactics.call('link', int(n), int(n))
  for (let i = 0; i < n * 2; i++) {
    const [from, to] = [int(n), int(n)]
    tactics.call('danger', from)
    tactics.call('prize', from)
    tactics.call('opening', from, real(0, 15))
    tactics.call('attack', from, to)
    tactics.call('troops')
    tactics.call('has_followup')
  }
  const sides = 1 + int(10)
  tactics.call('standings', sides, int(sides))
  for (let i = 0; i < sides; i++) tactics.call('score_for', i, int(12))
  for (let i = 0; i < 10; i++) tactics.call('finish', int(12), int(4), real(0, 8), real(0, 8), int(2))
}

console.log(`${rounds} rounds of each module, ${checks} checks: ${differences} differences`)
if (checks === 0 || differences > 0) process.exit(1)
