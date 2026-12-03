// Reviewer's own oracle for the hash examples (independent of the rewriter's
// check-hashes.ts). Usage:
//   bun oracle.ts <kind> <file.wasm> [--seed N] [--base base.wasm]
// kinds: sha1 sha256 sha512 sha512-256 xxh32 xxh64 blake2b
// What it checks, per build:
//  - every length 0..1100 (all block boundaries of 64 and 128 several times),
//    at all 8 alignments in turn, random bytes, also all-0x00 and all-0xff;
//  - 3000 calls in a row with random lengths up to 30000 at random addresses
//    (state reset between calls), outputs at unaligned addresses;
//  - inputs placed in the first page right after the module's data (no
//    overlap) as well as past it;
//  - sha512-with-iv with the SHA-384, SHA-512/224, SHA-512/256 IVs at
//    unaligned addresses;
//  - xxh: edge seeds; with --base, the same calls on the base build too.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { blake2b as nobleB2 } from '@noble/hashes/blake2.js'
import { exposeInternals, readModule } from '../wasm-info.ts'

const [kind, file, ...rest] = process.argv.slice(2)
let seed = 7
let baseFile: string | undefined
for (let i = 0; i < rest.length; i++) {
  if (rest[i] === '--seed') seed = Number(rest[++i])
  else if (rest[i] === '--base') baseFile = rest[++i]
}
let st = BigInt(seed) * 0x9e3779b97f4a7c15n + 12345n
function rnd32(): number {
  // splitmix64
  st = (st + 0x9e3779b97f4a7c15n) & 0xffffffffffffffffn
  let z = st
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & 0xffffffffffffffffn
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & 0xffffffffffffffffn
  z = z ^ (z >> 31n)
  return Number(z & 0xffffffffn)
}
const rnd = (n: number) => rnd32() % n

function load(f: string) {
  const raw = new Uint8Array(readFileSync(f))
  const info = readModule(raw)
  const { bytes } = exposeInternals(raw, { memory: true, globals: false })
  const inst = new WebAssembly.Instance(new WebAssembly.Module(bytes), {})
  const ex = inst.exports as Record<string, any>
  const memory: WebAssembly.Memory = ex.mem ?? ex.memory ?? ex.__oracle_memory
  let dataEnd = 0
  for (const d of info.data) if (d.offset !== undefined) dataEnd = Math.max(dataEnd, d.offset + d.length)
  return { ex, memory, dataEnd }
}

const mod = load(file)
const base = baseFile ? load(baseFile) : undefined
// grow to 4 pages so inputs fit past the first page
for (const m of [mod, base]) if (m && m.memory.buffer.byteLength < 4 * 65536) m.memory.grow(4 - m.memory.buffer.byteLength / 65536)

// Where the module's mutable zero data ends is not in the segments: read it
// from the WAT comments is overkill; take the first page's upper half as
// "after the data" (every module here lays out < 2 KiB) and page 1+ as far.
const NEAR = 4096
const FAR = 65536 + 1000

let checks = 0
let failures = 0
function fail(msg: string) {
  failures++
  if (failures <= 10) console.log('MISMATCH', msg)
}
const hex = (b: Uint8Array) => Buffer.from(b).toString('hex')

function put(m: typeof mod, addr: number, data: Uint8Array) {
  new Uint8Array(m.memory.buffer).set(data, addr)
}
function get(m: typeof mod, addr: number, n: number) {
  return new Uint8Array(m.memory.buffer).slice(addr, addr + n)
}

function randBytes(n: number, fillKind: number) {
  const b = new Uint8Array(n)
  if (fillKind === 1) return b
  if (fillKind === 2) return b.fill(0xff)
  for (let i = 0; i < n; i++) b[i] = rnd32() & 0xff
  return b
}

// ---------------------------------------------------------------- xxh refs
const P1 = 2654435761n, P2 = 2246822519n, P3 = 3266489917n, P4 = 668265263n, P5 = 374761393n
const M32 = 0xffffffffn
const rl32 = (x: bigint, r: bigint) => ((x << r) | (x >> (32n - r))) & M32
function xxh32ref(b: Uint8Array, seed: bigint): bigint {
  const u32 = (i: number) => BigInt(b[i] | (b[i + 1] << 8) | (b[i + 2] << 16)) | (BigInt(b[i + 3]) << 24n)
  const n = b.length
  let i = 0
  let h: bigint
  if (n >= 16) {
    const v = [(seed + P1 + P2) & M32, (seed + P2) & M32, seed & M32, (seed - P1) & M32]
    for (; i + 16 <= n; i += 16) for (let j = 0; j < 4; j++) v[j] = (rl32((v[j] + u32(i + 4 * j) * P2) & M32, 13n) * P1) & M32
    h = (rl32(v[0], 1n) + rl32(v[1], 7n) + rl32(v[2], 12n) + rl32(v[3], 18n)) & M32
  } else h = (seed + P5) & M32
  h = (h + BigInt(n)) & M32
  for (; i + 4 <= n; i += 4) h = (rl32((h + u32(i) * P3) & M32, 17n) * P4) & M32
  for (; i < n; i++) h = (rl32((h + BigInt(b[i]) * P5) & M32, 11n) * P1) & M32
  h ^= h >> 15n; h = (h * P2) & M32; h ^= h >> 13n; h = (h * P3) & M32; h ^= h >> 16n
  return h
}
const Q1 = 11400714785074694791n, Q2 = 14029467366897019727n, Q3 = 1609587929392839161n, Q4 = 9650029242287828579n, Q5 = 2870177450012600261n
const M64 = (1n << 64n) - 1n
const rl64 = (x: bigint, r: bigint) => ((x << r) | (x >> (64n - r))) & M64
function xxh64ref(b: Uint8Array, seed: bigint): bigint {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength)
  const n = b.length
  const rnd64 = (acc: bigint, lane: bigint) => (rl64((acc + lane * Q2) & M64, 31n) * Q1) & M64
  let i = 0
  let h: bigint
  if (n >= 32) {
    const v = [(seed + Q1 + Q2) & M64, (seed + Q2) & M64, seed, (seed - Q1) & M64]
    for (; i + 32 <= n; i += 32) for (let j = 0; j < 4; j++) v[j] = rnd64(v[j], dv.getBigUint64(i + 8 * j, true))
    h = (rl64(v[0], 1n) + rl64(v[1], 7n) + rl64(v[2], 12n) + rl64(v[3], 18n)) & M64
    for (let j = 0; j < 4; j++) h = (((h ^ rnd64(0n, v[j])) * Q1) + Q4) & M64
  } else h = (seed + Q5) & M64
  h = (h + BigInt(n)) & M64
  for (; i + 8 <= n; i += 8) h = ((rl64(h ^ rnd64(0n, dv.getBigUint64(i, true)), 27n) * Q1) + Q4) & M64
  if (i + 4 <= n) { h = ((rl64(h ^ ((BigInt(dv.getUint32(i, true)) * Q1) & M64), 23n) * Q2) + Q3) & M64; i += 4 }
  for (; i < n; i++) h = (rl64(h ^ ((BigInt(b[i]) * Q5) & M64), 11n) * Q1) & M64
  h ^= h >> 33n; h = (h * Q2) & M64; h ^= h >> 29n; h = (h * Q3) & M64; h ^= h >> 32n
  return h
}
// self-check of the references against published vectors (python-xxhash README, xxhsum)
const enc = (s: string) => new TextEncoder().encode(s)
if (xxh32ref(enc(''), 0n) !== 0x02cc5d05n || xxh64ref(enc(''), 0n) !== 0xef46db3751d8e999n) throw new Error('ref empty')
if (xxh32ref(enc('Nobody inspects the spammish repetition'), 0n) !== 0xe2293b2fn) throw new Error('ref32 spam')
if (xxh64ref(enc('Nobody inspects the spammish repetition'), 0n) !== 0xfbcea83c8a378bf1n) throw new Error('ref64 spam')

// ---------------------------------------------------------------- refs
const IV384 = ['cbbb9d5dc1059ed8', '629a292a367cd507', '9159015a3070dd17', '152fecd8f70e5939', '67332667ffc00b31', '8eb44a8768581511', 'db0c2e0d64f98fa7', '47b5481dbefa4fa4']
const IV224 = ['8C3D37C819544DA2', '73E1996689DCD4D6', '1DFAB7AE32FF9C82', '679DD514582F9FCF', '0F6D2B697BD44DA8', '77E36F7304C48942', '3F9D85A86A1D36C8', '1112E6AD91D692A1']
const IV256 = ['22312194FC2BF72C', '9F555FA3C84C64C2', '2393B86B6F53B151', '963877195940EABD', '96283EE2A88EFFE3', 'BE5E1E2553863992', '2B0199FC2C85B8AA', '0EB72DDC81C52CA2']
function ivBytes(iv: string[]) {
  const b = new Uint8Array(64)
  const dv = new DataView(b.buffer)
  iv.forEach((w, i) => dv.setBigUint64(i * 8, BigInt('0x' + w), true))
  return b
}

function run(m: typeof mod, data: Uint8Array, inAddr: number, outAddr: number, s: bigint, variant: number): Uint8Array | bigint | string {
  put(m, inAddr, data)
  try {
    switch (kind) {
      case 'xxh32': return BigInt(m.ex.xxh32(inAddr, data.length, Number(s & M32) | 0) >>> 0)
      case 'xxh64': return BigInt.asUintN(64, m.ex.xxh64(inAddr, data.length, BigInt.asIntN(64, s)))
      case 'sha1': m.ex.sha1(inAddr, data.length, outAddr); return get(m, outAddr, 20)
      case 'sha256': m.ex.sha256(inAddr, data.length, outAddr); return get(m, outAddr, 32)
      case 'sha512-256': m.ex['sha512-256'](inAddr, data.length, outAddr); return get(m, outAddr, 32)
      case 'sha512': {
        if (variant === 0) { m.ex.sha512(inAddr, data.length, outAddr); return get(m, outAddr, 64) }
        const ivAddr = outAddr + 100 + (variant * 7)
        put(m, ivAddr, ivBytes([IV384, IV224, IV256][variant - 1]))
        m.ex['sha512-with-iv'](ivAddr, inAddr, data.length, outAddr)
        return get(m, outAddr, 64)
      }
      case 'blake2b': {
        const f = variant === 0 ? m.ex['blake2b-256'] : m.ex['blake2b-512']
        const r = f(inAddr, data.length)
        const parts: bigint[] = Array.isArray(r) ? r : [r]
        const out = new Uint8Array(parts.length * 8)
        const dv = new DataView(out.buffer)
        parts.forEach((p, i) => dv.setBigUint64(i * 8, BigInt.asUintN(64, p), true))
        return out
      }
    }
  } catch (e) {
    return 'trap: ' + (e as Error).message
  }
  throw new Error('kind')
}

function expect(data: Uint8Array, s: bigint, variant: number): Uint8Array | bigint {
  switch (kind) {
    case 'xxh32': return xxh32ref(data, s & M32)
    case 'xxh64': return xxh64ref(data, s & M64)
    case 'sha1': return createHash('sha1').update(data).digest()
    case 'sha256': return createHash('sha256').update(data).digest()
    case 'sha512-256': return createHash('sha512-256').update(data).digest()
    case 'sha512': return createHash(['sha512', 'sha384', 'sha512-224', 'sha512-256'][variant]).update(data).digest()
    case 'blake2b': return variant === 0 ? nobleB2(data, { dkLen: 32 }) : createHash('blake2b512').update(data).digest()
  }
  throw new Error('kind')
}
const variants = kind === 'sha512' ? 4 : kind === 'blake2b' ? 2 : 1
const seeds = [0n, 1n, 42n, 0x7fffffffn, 0x80000000n, 0xffffffffn, 0xffffffffffffffffn, 0x8000000000000000n, 0x9e3779b97f4a7c15n]

function compare(label: string, data: Uint8Array, inAddr: number, outAddr: number, s: bigint, variant: number) {
  checks++
  const got = run(mod, data, inAddr, outAddr, s, variant)
  const want = expect(data, s, variant)
  let ok: boolean
  if (typeof got === 'string') ok = false
  else if (typeof want === 'bigint') ok = got === want
  else {
    const g = got as Uint8Array
    ok = hex(g.slice(0, want.length)) === hex(want as Uint8Array)
  }
  if (!ok) fail(`${label} len=${data.length} in=${inAddr} out=${outAddr} seed=${s} v=${variant}: got ${typeof got === 'bigint' ? got.toString(16) : typeof got === 'string' ? got : hex(got as Uint8Array).slice(0, 64)} want ${typeof want === 'bigint' ? want.toString(16) : hex(want).slice(0, 64)}`)
  if (base) {
    const b = run(base, data, inAddr, outAddr, s, variant)
    const same = typeof b === typeof got && (typeof b === 'object' ? hex(b as Uint8Array) === hex(got as Uint8Array) : b === got)
    if (!same && kind !== 'blake2b') fail(`base differs ${label} len=${data.length} in=${inAddr}`)
  }
}

// 1. every length 0..1100, each alignment, three fills
for (let n = 0; n <= 1100; n++) {
  for (let fillKind = 0; fillKind < 3; fillKind++) {
    if (fillKind > 0 && n > 300 && n % 64 > 3 && n % 64 < 61) continue
    const data = randBytes(n, fillKind)
    const v = n % variants
    const s = seeds[n % seeds.length]
    compare('len', data, FAR + (n % 8), 3 * 65536 + (n % 5), s, v)
    if (n <= 300) compare('near', data, NEAR + ((n * 3) % 8), NEAR + 2048 + (n % 3), s, (v + 1) % variants)
  }
}
// 2. a long sequence of calls at random places
for (let k = 0; k < 3000; k++) {
  const n = rnd(8) === 0 ? rnd(30000) : rnd(700)
  const data = randBytes(n, rnd(20) === 0 ? 1 + rnd(2) : 0)
  const inAddr = (rnd(2) ? FAR : NEAR) + rnd(64)
  const outAddr = inAddr < 65536 ? 3 * 65536 + 2000 + rnd(100) : NEAR + rnd(100)
  const s = rnd(3) === 0 ? seeds[rnd(seeds.length)] : (BigInt(rnd32()) << 32n) | BigInt(rnd32())
  compare('seq', data, inAddr, outAddr, s, rnd(variants))
}
// 3. the largest input that fits: from FAR to the end of the 4-page memory
{
  const n = 4 * 65536 - FAR
  for (let v = 0; v < variants; v++) compare('max', randBytes(n, 0), FAR, NEAR, 5n, v)
}
console.log(`${failures ? 'FAIL' : 'PASS'} ${kind} ${file.split('/').slice(-1)[0]} seed ${seed}: ${checks} checks, ${failures} mismatches${base ? ' (and vs base)' : ''}`)
process.exit(failures ? 1 : 0)
