// Known-answer oracle for the hash examples: calls each build's export on
// seeded random inputs of every length 0..300, lengths around block
// boundaries and a few large ones, at aligned and unaligned addresses, and
// compares the digest with node:crypto (SHA-1, SHA-2, BLAKE2b-512),
// @noble/hashes (BLAKE2b-256) or a JS reference (xxHash32/64).
//
// bun check-hashes.ts <kind> <file.wasm> [--seed N]
// kinds: sha1 sha256 sha512 sha512-256 blake2b xxh32 xxh64
// Exit 0: every digest matches; 1: a mismatch (printed).
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { blake2b } from '@noble/hashes/blake2.js'
import { exposeInternals, readModule } from '../wasm-info.ts'

const [kind, file, ...rest] = process.argv.slice(2)
let seed = 1
for (let i = 0; i < rest.length; i++) if (rest[i] === '--seed') seed = Number(rest[++i])

let s = (seed * 0x9e3779b9) >>> 0 || 1
function rnd(): number {
  s ^= s << 13; s >>>= 0
  s ^= s >>> 17
  s ^= s << 5; s >>>= 0
  return s
}

const raw = new Uint8Array(readFileSync(file))
const info = readModule(raw)
const { bytes } = exposeInternals(raw, { memory: true, globals: false })
const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {})
const ex = inst.exports as Record<string, any>
const memory: WebAssembly.Memory = ex.mem ?? ex.memory ?? ex.__oracle_memory
let dataEnd = 8
for (const d of info.data) if (d.offset !== undefined) dataEnd = Math.max(dataEnd, d.offset + d.length)
// Mutable data that is all zeros adds no bytes to a segment, so leave room
// past the last segment for it: 64 KiB on.
const free = 65536
const maxLen = 20000
const need = free + 8 + maxLen + 256
if (memory.buffer.byteLength < need) memory.grow(Math.ceil((need - memory.buffer.byteLength) / 65536))
if (dataEnd > 60000) throw new Error(`data ends at ${dataEnd}: move the scratch area`)

const lengths: number[] = []
for (let n = 0; n <= 300; n++) lengths.push(n)
for (const b of [64, 128]) for (let k = 1; k <= 24; k++) for (let d = -3; d <= 3; d++) lengths.push(k * b + d)
lengths.push(1000, 4095, 4096, 4097, 8191, 8192, 10000, maxLen)

const M32 = 0xffffffff
const P32 = [2654435761, 2246822519, 3266489917, 668265263, 374761393]
const rotl32 = (x: number, r: number) => ((x << r) | (x >>> (32 - r))) >>> 0
const mul32 = (a: number, b: number) => Math.imul(a, b) >>> 0
function xxh32(b: Uint8Array, seed: number): number {
  const rd = (i: number) => (b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24)) >>> 0
  const round = (acc: number, lane: number) => mul32(rotl32((acc + mul32(lane, P32[1])) >>> 0, 13), P32[0])
  let p = 0
  let h: number
  if (b.length >= 16) {
    let v1 = (seed + P32[0] + P32[1]) >>> 0, v2 = (seed + P32[1]) >>> 0, v3 = seed >>> 0, v4 = (seed - P32[0]) >>> 0
    while (p + 16 <= b.length) {
      v1 = round(v1, rd(p)); v2 = round(v2, rd(p + 4)); v3 = round(v3, rd(p + 8)); v4 = round(v4, rd(p + 12)); p += 16
    }
    h = (rotl32(v1, 1) + rotl32(v2, 7) + rotl32(v3, 12) + rotl32(v4, 18)) >>> 0
  } else h = (seed + P32[4]) >>> 0
  h = (h + b.length) >>> 0
  while (p + 4 <= b.length) { h = mul32(rotl32((h + mul32(rd(p), P32[2])) >>> 0, 17), P32[3]); p += 4 }
  while (p < b.length) { h = mul32(rotl32((h + mul32(b[p], P32[4])) >>> 0, 11), P32[0]); p++ }
  h ^= h >>> 15; h = mul32(h, P32[1]); h ^= h >>> 13; h = mul32(h, P32[2]); h ^= h >>> 16
  return h >>> 0
}
const M64 = (1n << 64n) - 1n
const P64 = [11400714785074694791n, 14029467366897019727n, 1609587929392839161n, 9650029242287828579n, 2870177450012600261n]
const rotl64 = (x: bigint, r: bigint) => ((x << r) | (x >> (64n - r))) & M64
function xxh64(b: Uint8Array, seed: bigint): bigint {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength)
  const round = (acc: bigint, lane: bigint) => (rotl64((acc + lane * P64[1]) & M64, 31n) * P64[0]) & M64
  const merge = (acc: bigint, v: bigint) => (((acc ^ round(0n, v)) * P64[0]) + P64[3]) & M64
  let p = 0
  let h: bigint
  if (b.length >= 32) {
    let v1 = (seed + P64[0] + P64[1]) & M64, v2 = (seed + P64[1]) & M64, v3 = seed, v4 = (seed - P64[0]) & M64
    while (p + 32 <= b.length) {
      v1 = round(v1, dv.getBigUint64(p, true)); v2 = round(v2, dv.getBigUint64(p + 8, true))
      v3 = round(v3, dv.getBigUint64(p + 16, true)); v4 = round(v4, dv.getBigUint64(p + 24, true)); p += 32
    }
    h = (rotl64(v1, 1n) + rotl64(v2, 7n) + rotl64(v3, 12n) + rotl64(v4, 18n)) & M64
    h = merge(merge(merge(merge(h, v1), v2), v3), v4)
  } else h = (seed + P64[4]) & M64
  h = (h + BigInt(b.length)) & M64
  while (p + 8 <= b.length) { h = ((rotl64(h ^ round(0n, dv.getBigUint64(p, true)), 27n) * P64[0]) + P64[3]) & M64; p += 8 }
  if (p + 4 <= b.length) { h = ((rotl64(h ^ ((BigInt(dv.getUint32(p, true)) * P64[0]) & M64), 23n) * P64[1]) + P64[2]) & M64; p += 4 }
  while (p < b.length) { h = (rotl64(h ^ ((BigInt(b[p]) * P64[4]) & M64), 11n) * P64[0]) & M64; p++ }
  h ^= h >> 33n; h = (h * P64[1]) & M64; h ^= h >> 29n; h = (h * P64[2]) & M64; h ^= h >> 32n
  return h
}

const IV: Record<string, bigint[]> = {
  sha512: [0x6a09e667f3bcc908n, 0xbb67ae8584caa73bn, 0x3c6ef372fe94f82bn, 0xa54ff53a5f1d36f1n, 0x510e527fade682d1n, 0x9b05688c2b3e6c1fn, 0x1f83d9abfb41bd6bn, 0x5be0cd19137e2179n],
  sha384: [0xcbbb9d5dc1059ed8n, 0x629a292a367cd507n, 0x9159015a3070dd17n, 0x152fecd8f70e5939n, 0x67332667ffc00b31n, 0x8eb44a8768581511n, 0xdb0c2e0d64f98fa7n, 0x47b5481dbefa4fa4n],
  'sha512-224': [0x8c3d37c819544da2n, 0x73e1996689dcd4d6n, 0x1dfab7ae32ff9c82n, 0x679dd514582f9fcfn, 0x0f6d2b697bd44da8n, 0x77e36f7304c48942n, 0x3f9d85a86a1d36c8n, 0x1112e6ad91d692a1n],
  'sha512-256': [0x22312194fc2bf72cn, 0x9f555fa3c84c64c2n, 0x2393b86b6f53b151n, 0x963877195940eabdn, 0x96283ee2a88effe3n, 0xbe5e1e2553863992n, 0x2b0199fc2c85b8aan, 0x0eb72ddc81c52ca2n],
}
const OUT: Record<string, number> = { sha384: 48, 'sha512-224': 28, 'sha512-256': 32, sha512: 64 }

const hex = (b: Uint8Array) => Buffer.from(b).toString('hex')
let checks = 0
let fail = 0
function expect(what: string, got: string, want: string) {
  checks++
  if (got !== want) {
    fail++
    if (fail <= 5) console.log(`MISMATCH ${what}\n  got  ${got}\n  want ${want}`)
  }
}
function limbsToBytes(limbs: bigint[]): Uint8Array {
  const out = new Uint8Array(limbs.length * 8)
  const dv = new DataView(out.buffer)
  limbs.forEach((l, i) => dv.setBigUint64(i * 8, BigInt.asUintN(64, l), true))
  return out
}

for (const len of lengths) {
  const align = rnd() & 7
  const inAt = free + align
  const outAt = free + 8 + maxLen + 64
  const mem = () => new Uint8Array(memory.buffer)
  const input = new Uint8Array(len)
  for (let i = 0; i < len; i++) input[i] = rnd() & 0xff
  if (len > 0 && (rnd() & 3) === 0) input.fill(rnd() & 1 ? 0xff : 0)
  mem().set(input, inAt)
  const want = (alg: string) => createHash(alg).update(input).digest('hex')
  const tag = `${kind} len=${len} at=${inAt}`
  switch (kind) {
    case 'sha1': case 'sha256': case 'sha512': case 'sha512-256': {
      const n = kind === 'sha1' ? 20 : kind === 'sha256' ? 32 : kind === 'sha512' ? 64 : 32
      mem().fill(0xa5, outAt, outAt + 128)
      ex[kind](inAt, len, outAt)
      expect(tag, hex(mem().slice(outAt, outAt + n)), want(kind))
      expect(`${tag} (bytes after the digest)`, hex(mem().slice(outAt + n, outAt + 128)), 'a5'.repeat(128 - n))
      if (kind === 'sha512') {
        for (const name of ['sha512', 'sha384', 'sha512-224', 'sha512-256']) {
          const ivAt = outAt + 256
          const dv = new DataView(memory.buffer)
          IV[name].forEach((w, i) => dv.setBigUint64(ivAt + i * 8, w, true))
          ex['sha512-with-iv'](ivAt, inAt, len, outAt)
          expect(`${tag} with-iv ${name}`, hex(mem().slice(outAt, outAt + OUT[name])), want(name))
        }
      }
      break
    }
    case 'blake2b': {
      const h256 = ex['blake2b-256'](inAt, len) as bigint[]
      expect(`${tag} 256`, hex(limbsToBytes(h256)), hex(blake2b(input, { dkLen: 32 })))
      const h512 = ex['blake2b-512'](inAt, len) as bigint[]
      expect(`${tag} 512`, hex(limbsToBytes(h512)), want('blake2b512'))
      break
    }
    case 'xxh32': {
      for (const sd of [0, 1, 42, 0xffffffff, 0x9e3779b1, rnd()]) {
        const got = (ex.xxh32(inAt, len, sd | 0) as number) >>> 0
        expect(`${tag} seed=${sd}`, got.toString(16), xxh32(input, sd >>> 0).toString(16))
      }
      break
    }
    case 'xxh64': {
      for (const sd of [0n, 1n, 42n, M64, 0x9e3779b97f4a7c15n, BigInt(rnd()) << 32n | BigInt(rnd())]) {
        const got = BigInt.asUintN(64, ex.xxh64(inAt, len, BigInt.asIntN(64, sd)) as bigint)
        expect(`${tag} seed=${sd}`, got.toString(16), xxh64(input, sd).toString(16))
      }
      break
    }
    default: throw new Error(`unknown kind ${kind}`)
  }
}
console.log(`${kind} ${file}: ${checks} checks, ${fail} mismatches (seed ${seed}, ${lengths.length} lengths)`)
process.exit(fail ? 1 : 0)
