// Known-answer oracle for the crypto-misc examples: calls a build's exports
// on seeded random inputs and compares what they compute with a reference
// written here in JS (Gimli, Gimli-Hash, xoroshiro128+ from its C source)
// or with node's Buffer (base64url).
//
// bun check-crypto.ts <kind> <file.wasm> [--seed N] [--state-at A]
// kinds: gimli pow pow-seq base64url xoroshiro
// Exit 0: everything matches; 1: a mismatch (printed).
import { readFileSync } from 'node:fs'
import { exposeInternals } from '../wasm-info.ts'

const [kind, file, ...rest] = process.argv.slice(2)
let seed = 1
let stateAt = 56
for (let i = 0; i < rest.length; i++) {
  if (rest[i] === '--seed') seed = Number(rest[++i])
  if (rest[i] === '--state-at') stateAt = Number(rest[++i])
}

let s = (seed * 0x9e3779b9) >>> 0 || 1
function rnd(): number {
  s ^= s << 13; s >>>= 0
  s ^= s >>> 17
  s ^= s << 5; s >>>= 0
  return s
}
const bytes = (n: number) => Uint8Array.from({ length: n }, () => rnd() & 255)

const raw = new Uint8Array(readFileSync(file))
const { bytes: wasm } = exposeInternals(raw, { memory: true, globals: false })
const inst = new WebAssembly.Instance(new WebAssembly.Module(wasm), {})
const ex = inst.exports as Record<string, any>
const memory: WebAssembly.Memory = ex.mem ?? ex.memory ?? ex.__oracle_memory
if (memory.buffer.byteLength < 4 * 65536) memory.grow(4 - memory.buffer.byteLength / 65536)
const mem = () => new Uint8Array(memory.buffer)
const FREE = 65536

let failures = 0
const kinds = new Map<string, number>()
let checks = 0
function fail(msg: string) {
  failures++
  if (failures <= 20) console.log(`MISMATCH ${msg}`)
  kinds.set(msg.replace(/.*\[(.*)\]$/, '$1').replace(/^(?!a byte|ASCII).*/, 'other'), (kinds.get(msg.replace(/.*\[(.*)\]$/, '$1').replace(/^(?!a byte|ASCII).*/, 'other')) ?? 0) + 1)
}
const hex = (b: Uint8Array) => Buffer.from(b).toString('hex')
const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i])

// --- Gimli, from the specification's reference code
const rotl32 = (x: number, r: number) => ((x << r) | (x >>> (32 - r))) >>> 0
function gimli(st: Uint32Array) {
  for (let round = 24; round > 0; round--) {
    for (let c = 0; c < 4; c++) {
      const x = rotl32(st[c], 24), y = rotl32(st[4 + c], 9), z = st[8 + c]
      st[8 + c] = x ^ (z << 1) ^ ((y & z) << 2)
      st[4 + c] = y ^ x ^ ((x | z) << 1)
      st[c] = z ^ y ^ ((x & y) << 3)
    }
    if ((round & 3) === 0) { [st[0], st[1]] = [st[1], st[0]]; [st[2], st[3]] = [st[3], st[2]] }
    if ((round & 3) === 2) { [st[0], st[2]] = [st[2], st[0]]; [st[1], st[3]] = [st[3], st[1]] }
    if ((round & 3) === 0) st[0] ^= (0x9e377900 | round) >>> 0
  }
}
function gimliHash(input: Uint8Array, outLen: number): Uint8Array {
  const st = new Uint32Array(12)
  const s8 = new Uint8Array(st.buffer)
  let off = 0
  let len = input.length
  while (len >= 16) {
    for (let i = 0; i < 16; i++) s8[i] ^= input[off + i]
    gimli(st); off += 16; len -= 16
  }
  for (let i = 0; i < len; i++) s8[i] ^= input[off + i]
  s8[len] ^= 0x1f
  s8[15] ^= 0x80
  gimli(st)
  const out = new Uint8Array(outLen)
  let o = 0
  while (outLen > 0) {
    const n = Math.min(outLen, 16)
    out.set(s8.subarray(0, n), o)
    o += n; outLen -= n
    if (outLen > 0) gimli(st)
  }
  return out
}
// Known answers: the permutation's test vector from the specification, and
// Gimli-Hash's (32 bytes of output) from its reference implementation.
{
  const st = Uint32Array.from({ length: 12 }, (_, i) => (Math.imul(Math.imul(i, i), i) + Math.imul(i, 0x9e3779b9)) >>> 0)
  gimli(st)
  const want = 'ba11c85a 91bad119 380ce880 d24c2c68 3eceffea 277a921c 4f73a0bd da5a9cd8 84b673f0 34e52ff7 9e2bef49 f41bb8d6'
  const got = [...st].map(x => x.toString(16).padStart(8, '0')).join(' ')
  if (got !== want) { console.log(`JS gimli is wrong: ${got}`); process.exit(2) }
}

function checkGimli() {
  const at = FREE
  for (let t = 0; t < 2000; t++) {
    const st = new Uint32Array(12)
    if (t > 0) for (let i = 0; i < 12; i++) st[i] = t < 1000 ? rnd() : [0, 0xffffffff, rnd() & 1, 1 << (rnd() & 31)][rnd() & 3]
    const before = new Uint8Array(st.buffer).slice()
    mem().set(before, at)
    ex.gimli(at)
    gimli(st)
    checks++
    if (!same(mem().subarray(at, at + 48), new Uint8Array(st.buffer))) fail(`gimli(${hex(before)})`)
  }
  const inAt = FREE + 1
  const outAt = 3 * 65536 + 3
  const lens: number[] = []
  for (let n = 0; n <= 200; n++) lens.push(n)
  lens.push(255, 256, 257, 1000, 4096, 10000)
  for (const n of lens) {
    for (const outLen of [0, 1, 4, 15, 16, 17, 31, 32, 33, 48, 64, 100, rnd() % 300]) {
      const input = bytes(n)
      mem().set(input, inAt)
      const guard = bytes(outLen + 16)
      mem().set(guard, outAt)
      ex['gimli-hash'](inAt, n, outAt, outLen)
      const want = gimliHash(input, outLen)
      checks++
      if (!same(mem().subarray(outAt, outAt + outLen), want)) fail(`gimli-hash(len ${n}, out ${outLen})`)
      if (!same(mem().subarray(outAt + outLen, outAt + outLen + 16), guard.subarray(outLen))) fail(`gimli-hash(len ${n}, out ${outLen}) wrote past its output`)
    }
  }
  // Gimli-Hash's published answers
  const kat: [string, string][] = [
    ["There's plenty for the both of us, may the best Dwarf win.", '4afb3ff784c7ad6943d49cf5da79facfa7c4434e1ce44f5dd4b28f91a84d22c8'],
    ["If anyone was to ask for my opinion, which I note they're not, I'd say we were taking the long way around.", 'ba82a16a7b224c15bed8e8bdc88903a4006bc7beda78297d96029203ef08e07c'],
    ['Speak words we can all understand!', '8dd4d132059b72f8e8493f9afb86c6d86263e7439fc64cbb361fcbccf8b01267'],
    ["It's true you don't see many Dwarf-women. And in fact, they are so alike in voice and appearance, that they are often mistaken for Dwarf-men. And this in turn has given rise to the belief that there are no Dwarf-women, and that Dwarves just spring out of holes in the ground! Which is, of course, ridiculous.", '8887a5367d961d6734ee1a0d4aee09caca7fd6b606096ff69d8ce7b9a496cd2f'],
    ['', 'b0634b2c0b082aedc5c0a2fe4ee3adcfc989ec05de6f00addb04b3aaac271f67'],
  ]
  for (const [text, want] of kat) {
    const input = new TextEncoder().encode(text)
    checks++
    if (hex(gimliHash(input, 32)) !== want) fail(`JS gimli-hash KAT "${text.slice(0, 20)}": ${hex(gimliHash(input, 32))}`)
    mem().set(input, inAt)
    ex['gimli-hash'](inAt, input.length, outAt, 32)
    checks++
    if (hex(mem().slice(outAt, outAt + 32)) !== want) fail(`gimli-hash KAT "${text.slice(0, 20)}"`)
  }
}

// --- pow.ents: the hash of challenge || nonce, and its trailing zero bits
function powBits(ch: Uint8Array, nonce: number): number {
  const input = new Uint8Array(36)
  input.set(ch)
  new DataView(input.buffer).setUint32(32, nonce >>> 0, true)
  const h = new DataView(gimliHash(input, 4).buffer).getUint32(0, true)
  if (h === 0) return 32
  return 31 - Math.clz32(h & -h)
}
function checkPow() {
  const at = FREE + 5
  for (let t = 0; t < 3000; t++) {
    const ch = bytes(32)
    mem().set(ch, at)
    const nonce = t % 3 === 0 ? rnd() : rnd() % 1000
    const d = [0, 1, 2, 3, 4, 8, 31, 32, 33, 0xffffffff, rnd() % 40][t % 11]
    const got = ex.verify(at, d, nonce)
    checks++
    if (got !== (powBits(ch, nonce) >= d ? 1 : 0)) fail(`verify(d ${d}, nonce ${nonce}) = ${got}`)
  }
  for (let t = 0; t < 120; t++) {
    const ch = bytes(32)
    mem().set(ch, at)
    const d = t % 11
    let want = 0
    while (powBits(ch, want) < d) want++
    const got = ex.solve(at, d) >>> 0
    checks++
    if (got !== want) fail(`solve(d ${d}) = ${got}, want ${want}`)
  }
}

// --- pow-sequential.ents: the challenge absorbed, then `iterations` more permutations
function checkPowSeq() {
  const at = FREE + 9
  for (let t = 0; t < 400; t++) {
    const ch = bytes(32)
    mem().set(ch, at)
    const iterations = t < 300 ? t % 60 : rnd() % 2000
    ex.solve(at, iterations)
    const st = new Uint32Array(12)
    const s8 = new Uint8Array(st.buffer)
    for (let i = 0; i < 16; i++) s8[i] = ch[i]
    gimli(st)
    for (let i = 0; i < 16; i++) s8[i] ^= ch[16 + i]
    gimli(st)
    for (let i = 0; i < iterations; i++) gimli(st)
    checks++
    if (!same(mem().subarray(stateAt, stateAt + 48), s8)) fail(`solve(iterations ${iterations}): state at ${stateAt}`)
  }
}

// --- base64url.ents against Buffer
const ALPHA = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
function checkBase64url() {
  const inAt = FREE + 1
  const outAt = 2 * 65536 + 7
  const INVALID = 0xffffffff
  const lens: number[] = []
  for (let n = 0; n <= 120; n++) lens.push(n)
  lens.push(255, 256, 1000, 3000, 3001, 3002)
  for (const n of lens) {
    const input = bytes(n)
    const code = Buffer.from(input).toString('base64url')
    for (const room of [code.length, code.length - 1, code.length + 1, code.length + 5, 0]) {
      if (room < 0) continue
      mem().set(input, inAt)
      const guard = bytes(room + 8)
      mem().set(guard, outAt)
      const got = ex.encode(inAt, n, outAt, room) >>> 0
      checks++
      if (room >= code.length) {
        if (got !== code.length) fail(`encode(len ${n}, room ${room}) = ${got}`)
        else if (Buffer.from(mem().subarray(outAt, outAt + got)).toString('latin1') !== code) fail(`encode(len ${n}) bytes`)
        if (!same(mem().subarray(outAt + got, outAt + room + 8), guard.subarray(got))) fail(`encode(len ${n}, room ${room}) wrote past its count`)
      } else {
        if (got !== INVALID) fail(`encode(len ${n}, room ${room}) too small = ${got}`)
        if (!same(mem().subarray(outAt, outAt + room + 8), guard)) fail(`encode(len ${n}, room ${room}) wrote though it failed`)
      }
    }
  }
  // decode: valid strings of every length, then strings with a bad character
  const decodedLen = (m: number) => Math.floor(m / 4) * 3 + [0, 0, 1, 2][m % 4]
  const tryDecode = (text: Uint8Array, room: number, what: string) => {
    mem().set(text, inAt)
    const guard = bytes(room + 8)
    mem().set(guard, outAt)
    const got = ex.decode(inAt, text.length, outAt, room) >>> 0
    const str = Buffer.from(text).toString('latin1')
    const valid = [...str].every(c => ALPHA.includes(c)) && text.length % 4 !== 1 && decodedLen(text.length) <= room
    checks++
    if (!valid) {
      if (got !== INVALID) fail(`decode(${what} ${JSON.stringify(str.slice(0, 40))}, room ${room}) = ${got}, want invalid${text.some(b => b >= 128) ? ' [a byte past ASCII]' : ' [ASCII only]'}`)
      return
    }
    const want = Buffer.from(str, 'base64url')
    if (got !== want.length) fail(`decode(${what} ${JSON.stringify(str.slice(0, 40))}, room ${room}) = ${got}, want ${want.length}`)
    else if (!same(mem().subarray(outAt, outAt + got), want)) fail(`decode(${what} ${JSON.stringify(str.slice(0, 40))}) bytes`)
    if (got !== INVALID && !same(mem().subarray(outAt + got, outAt + room + 8), guard.subarray(got))) fail(`decode(${what}) wrote past its count`)
  }
  for (let m = 0; m <= 130; m++) {
    for (let t = 0; t < 6; t++) {
      const text = Uint8Array.from({ length: m }, () => ALPHA.charCodeAt(rnd() & 63))
      const need = decodedLen(m)
      tryDecode(text, Math.max(0, [need, need + 3, need - 1, 0, need, need][t]), 'valid')
      if (m > 0) {
        const bad = text.slice()
        const k = rnd() % m
        // a byte outside the alphabet: ASCII, a byte past ASCII, or padding
        const pick = rnd() % 4
        bad[k] = pick === 0 ? 128 + (rnd() & 127) : pick === 1 ? '=+/ .\n'.charCodeAt(rnd() % 6) : pick === 2 ? rnd() & 255 : 0
        if (ALPHA.includes(String.fromCharCode(bad[k]))) bad[k] = 0xC1
        tryDecode(bad, need + 2, 'bad')
      }
    }
  }
  for (let t = 0; t < 2000; t++) tryDecode(bytes(rnd() % 40), 100, 'random')
}

// --- xoroshiro128+, from its C source
const M64 = (1n << 64n) - 1n
const rotl64 = (x: bigint, k: bigint) => ((x << k) | (x >> (64n - k))) & M64
function next(st: bigint[]): bigint {
  const s0 = st[0]
  let s1 = st[1]
  const r = (s0 + s1) & M64
  s1 ^= s0
  st[0] = rotl64(s0, 24n) ^ s1 ^ ((s1 << 16n) & M64)
  st[1] = rotl64(s1, 37n)
  return r
}
function jump(st: bigint[], words: bigint[]) {
  let t0 = 0n, t1 = 0n
  for (const w of words) for (let b = 0n; b < 64n; b++) {
    if ((w >> b) & 1n) { t0 ^= st[0]; t1 ^= st[1] }
    next(st)
  }
  st[0] = t0; st[1] = t1
}
const JUMP = [0xdf900294d8f554a5n, 0x170865df4b3201fcn]
const LONG_JUMP = [0xd2a98b26625eee7bn, 0xdddf9b1090aa7ac1n]
function checkXoroshiro() {
  const at = FREE + 3
  const dv = () => new DataView(memory.buffer)
  const r64 = () => (BigInt(rnd()) << 32n) | BigInt(rnd())
  for (let t = 0; t < 3000; t++) {
    const st = t === 0 ? [1n, 2n] : [r64(), t % 7 === 0 ? 0n : r64()]
    dv().setBigUint64(at, st[0], true)
    dv().setBigUint64(at + 8, st[1], true)
    const op = t % 5
    const what = `${['next', 'next', 'next', 'jump', 'long-jump'][op]}(${st[0].toString(16)}, ${st[1].toString(16)})`
    if (op < 3) {
      const got = BigInt.asUintN(64, ex.next(at))
      const want = next(st)
      checks++
      if (got !== want) fail(`${what} = ${got.toString(16)}, want ${want.toString(16)}`)
    } else if (op === 3) { ex.jump(at); jump(st, JUMP) } else { ex['long-jump'](at); jump(st, LONG_JUMP) }
    checks++
    if (dv().getBigUint64(at, true) !== st[0] || dv().getBigUint64(at + 8, true) !== st[1]) fail(`${what}: state`)
  }
}

const run: Record<string, () => void> = { gimli: checkGimli, pow: checkPow, 'pow-seq': checkPowSeq, base64url: checkBase64url, xoroshiro: checkXoroshiro }
if (!run[kind]) { console.log(`unknown kind ${kind}`); process.exit(2) }
run[kind]()
console.log(`${kind} ${file}: ${checks} checks, ${failures} mismatches${failures ? ' ' + JSON.stringify(Object.fromEntries(kinds)) : ''}`)
process.exit(failures ? 1 : 0)
