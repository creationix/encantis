// The binary the `wasm` command writes: the compiler's WAT assembled by wabt,
// optimized by binaryen (optimize.ts), and measured.

import { brotliCompressSync, gzipSync } from 'node:zlib'
import wabt from 'wabt'
import { messageOf, WABT_FEATURES } from './optimize'

export * from './optimize'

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

// Sizes of a module compressed as a server would store it, at the highest
// levels: gzip -9 and brotli quality 11.
export function gzipSize(wasm: Uint8Array): number {
  return gzipSync(wasm, { level: 9 }).length
}

export function brotliSize(wasm: Uint8Array): number {
  return brotliCompressSync(wasm).length
}
