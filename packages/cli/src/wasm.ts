// The binary the `wasm` command writes: the compiler's WAT assembled by wabt,
// optimized in this process by binaryen, and measured.
//
// binaryen is the npm package, pinned to one version in package.json and
// bundled into the release binary, so the same source and the same encantis
// give the same bytes on every machine; `encantis --version` names it. It is
// a 14 MB script, imported only by a build that optimizes.

import binaryenPackage from 'binaryen/package.json'
import { brotliCompressSync, gzipSync } from 'node:zlib'
import wabt from 'wabt'

export type Binaryen = typeof import('binaryen').default
type BinaryenModule = ReturnType<Binaryen['readBinary']>

export const BINARYEN_VERSION: string = binaryenPackage.version

// 'optimize' (-O) is binaryen's -Oz. 'release' (--release) is the smallest
// module of several tries, see release().
export type OptimizeMode = 'optimize' | 'release'

// Why a module was not optimized, in a sentence for the command line.
export class OptimizeError extends Error {}

// What wabt reads: SIMD, multi-value and bulk memory, on top of what it reads
// by default (mutable globals, saturating float-to-int, sign extension,
// reference types).
export const WABT_FEATURES = { simd: true, multi_value: true, bulk_memory: true }

// The module the compiler's WAT is, as wabt reads it.
export async function watToWasm(name: string, wat: string): Promise<Uint8Array> {
  const { parseWat } = await wabt()
  try {
    const module = parseWat(name, wat, WABT_FEATURES)
    try {
      module.validate()
      return module.toBinary({}).buffer
    } finally {
      module.destroy()
    }
  } catch (e) {
    // wabt is wasm itself, with 2 GiB for the text and all it makes of it.
    if (!/^Aborted|out of memory|memory access out of bounds/i.test(messageOf(e))) throw e
    throw new Error(`wabt, which assembles the module, ran out of its 2 GiB of memory: the module's text is ${wat.length} characters`)
  }
}

// The module optimized, or an OptimizeError: binaryen could not be loaded,
// does not accept the module, threw, or wrote a module that does not
// validate. The caller decides whether to fall back to the module as it was.
// binaryen is the package's unless `load` gives it: the editor extension's
// bundle cannot hold binaryen's top-level await, and imports a copy of the
// same file shipped beside it.
export async function optimizeWasm(
  wasm: Uint8Array,
  mode: OptimizeMode,
  load: () => Promise<Binaryen> = loadBinaryen,
): Promise<Uint8Array> {
  return (await optimizeByPlan(wasm, mode, load)).wasm
}

// What was run over a module to optimize it: binaryen's passes `passes`, if
// any, once, and then its default pipeline at each of `levels`, repeated at
// -Oz while the module shrinks where `converge`.
export interface Plan {
  passes: string[]
  levels: [optimizeLevel: number, shrinkLevel: number][]
  converge: boolean
}

// optimizeWasm, and the plan that made what it gives: null for the module as
// it was, which a release build keeps where nothing made it smaller.
export async function optimizeByPlan(
  wasm: Uint8Array,
  mode: OptimizeMode,
  load: () => Promise<Binaryen> = loadBinaryen,
): Promise<{ wasm: Uint8Array; plan: Plan | null }> {
  let binaryen: Binaryen
  try {
    binaryen = await load()
  } catch (e) {
    if (e instanceof OptimizeError) throw e
    throw new OptimizeError(`binaryen ${BINARYEN_VERSION} could not be loaded: ${messageOf(e)}`)
  }
  try {
    const optimized = mode === 'release' ? release(binaryen, wasm) : { wasm: runPlan(binaryen, read(binaryen, wasm), OZ, emit), plan: OZ }
    if (optimized.plan) dispose(read(binaryen, optimized.wasm, "binaryen's output"))
    return optimized
  } catch (e) {
    if (e instanceof OptimizeError) throw e
    throw new OptimizeError(`binaryen failed: ${messageOf(e)}`)
  }
}

// What a plan makes of a module given as text, whose instructions have
// places (`;;@ file:line:column`): the module, with a source map of them, and
// the name each function it imports and each of its own had in the text.
export interface Traced {
  wasm: Uint8Array
  length: number
  map: string
  imports: string[]
  functions: string[]
}

export async function traceWasm(text: string, plan: Plan, load: () => Promise<Binaryen> = loadBinaryen): Promise<Traced> {
  const binaryen = await load()
  const module = binaryen.parseText(text)
  module.setFeatures(features(binaryen))
  return runPlan(binaryen, module, plan, (from) => {
    const { binary, sourceMap } = from.emitBinary('map')
    const all = Array.from({ length: from.getNumFunctions() }, (_, i) => binaryen.getFunctionInfo(from.getFunctionByIndex(i)))
    const names = (imported: boolean) => all.filter((f) => !!f.base === imported).map((f) => f.name)
    return { wasm: binary, length: binary.length, map: sourceMap ?? '', imports: names(true), functions: names(false) }
  })
}

// Sizes of a module compressed as a server would store it, at the highest
// levels: gzip -9 and brotli quality 11.
export function gzipSize(wasm: Uint8Array): number {
  return gzipSync(wasm, { level: 9 }).length
}

export function brotliSize(wasm: Uint8Array): number {
  return brotliCompressSync(wasm).length
}

let binaryenModule: Promise<Binaryen> | undefined

function loadBinaryen(): Promise<Binaryen> {
  binaryenModule ??= import('binaryen').then(
    (binaryen) => binaryen.default,
    (e) => {
      throw new OptimizeError(`binaryen ${BINARYEN_VERSION} could not be loaded: ${messageOf(e)}`)
    },
  )
  return binaryenModule
}

// What binaryen may read and write: WebAssembly 2.0, which is what wabt
// accepts above. The optimizer may use one of these where the input did not
// (i32.extend8_s for a pair of shifts), never anything newer. binaryen
// requires bulk-memory-opt (memory.copy, memory.fill) with bulk memory.
function features(binaryen: Binaryen): number {
  const F = binaryen.Features
  return (
    F.MutableGlobals |
    F.NontrappingFPToInt |
    F.SignExt |
    F.SIMD128 |
    F.BulkMemory |
    F.BulkMemoryOpt |
    F.Multivalue |
    F.ReferenceTypes
  )
}

// binaryen's settings are global: every one the optimizer reads is set before
// each run, the levels as given and the rest to binaryen's defaults, which
// assume nothing of the program (traps happen, low memory is used, imported
// memory is not zeroed, floats are exact). No debug info: no name section.
function settings(binaryen: Binaryen, optimizeLevel: number, shrinkLevel: number): void {
  binaryen.setOptimizeLevel(optimizeLevel)
  binaryen.setShrinkLevel(shrinkLevel)
  binaryen.setDebugInfo(false)
  // As wasm-opt does when it writes an optimized module: Stack IR drops
  // local.set/local.get pairs the tree IR needs. Without it the module is a
  // few bytes larger than `wasm-opt -Oz` makes it.
  binaryen.setGenerateStackIR(true)
  binaryen.setOptimizeStackIR(true)
  binaryen.setTrapsNeverHappen(false)
  binaryen.setLowMemoryUnused(false)
  binaryen.setZeroFilledMemory(false)
  binaryen.setFastMath(false)
  binaryen.setClosedWorld(false)
  binaryen.clearPassArguments()
  binaryen.clearPassesToSkip()
}

// The module in binaryen, checked: one that does not validate is refused
// (binaryen has printed why, on stderr).
function read(binaryen: Binaryen, wasm: Uint8Array, what = 'the module'): BinaryenModule {
  const module = binaryen.readBinary(wasm)
  module.setFeatures(features(binaryen))
  if (!module.validate()) {
    dispose(module)
    throw new OptimizeError(`${what} does not validate in binaryen (its report is above)`)
  }
  return module
}

// binaryen's default pipeline at -Oz, once: what `wasm-opt -Oz` writes, byte
// for byte.
const OZ: Plan = { passes: [], levels: [[2, 2]], converge: false }

const emit = (module: BinaryenModule) => module.emitBinary()

// The smallest of: -Oz, -O3 then -Oz, and binaryen's rse pass once then -Oz,
// each repeated at -Oz while the module keeps shrinking (as wasm-opt
// --converge does), and the module as it came, since binaryen's rewriting of
// multi-value code can make a module larger than it was. Ties go to the
// first.
//
// Measured when this was added, over the 93 programs then in examples/ and
// lib/ (57192 bytes at -O), it took 3.5% off -O: repeating 0.7%, keeping a
// module as it came 2.6%, the -O3 try 0.2%. ed25519's point.ents is a module
// kept as it came: -Oz grows it from 7162 bytes to 8090.
// The rse try was added later (#172): -Oz runs coalesce-locals before rse,
// which can leave a store of a counter's zero that rse run first removes. Over
// the 96 programs then (59474 bytes) it took 45 bytes off, in 10 of them. It is
// a try of its own, never in place of another: before the loop lowerings of
// that change, rse run first in both tries grew generics/sort.ents from 341
// bytes to 357.
// Stripping custom sections would take nothing off: wabt writes none, and
// binaryen without debug info adds none.
const RELEASE: Plan[] = [
  { passes: [], levels: [[2, 2]], converge: true },
  { passes: [], levels: [[3, 0], [2, 2]], converge: true },
  { passes: ['rse'], levels: [[2, 2]], converge: true },
]

function release(binaryen: Binaryen, wasm: Uint8Array): { wasm: Uint8Array; plan: Plan | null } {
  const tries = [...RELEASE.map((plan) => ({ wasm: runPlan(binaryen, read(binaryen, wasm), plan, emit), plan })), { wasm, plan: null }]
  return tries.reduce((best, next) => (next.wasm.length < best.wasm.length ? next : best))
}

const MAX_ROUNDS = 10

// What `write` gives of the module after a plan, which disposes of the module.
function runPlan<T extends { length: number }>(binaryen: Binaryen, module: BinaryenModule, { passes, levels, converge }: Plan, write: (module: BinaryenModule) => T): T {
  try {
    if (passes.length > 0) {
      settings(binaryen, 2, 2)
      module.runPasses(passes)
    }
    for (const [optimizeLevel, shrinkLevel] of levels) {
      settings(binaryen, optimizeLevel, shrinkLevel)
      module.optimize()
    }
    let best = write(module)
    for (let round = 0; converge && round < MAX_ROUNDS; round++) {
      settings(binaryen, 2, 2)
      module.optimize()
      const next = write(module)
      if (next.length >= best.length) break
      best = next
    }
    return best
  } finally {
    dispose(module)
  }
}

// After binaryen aborts every call into it throws: what it threw first is
// what is said.
function dispose(module: BinaryenModule): void {
  try {
    module.dispose()
  } catch {}
}

export function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}
