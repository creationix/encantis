// The ed25519 group's own oracle: an ed25519.ents build against node:crypto
// (OpenSSL's Ed25519), and the RFC 8032 section 7.1 vectors.
//
//   bun oracle.ts <ed25519.ents.wasm> [--keys N] [--seed S] [--max-len L] [--json]
//
// For each of N keys from random seeds: derive-pubkey against node's public
// key; sign of messages of many lengths (0 to L, the edges of every 64- and
// 128-byte boundary and of the module's buffers) against node's signature;
// verify of the module's own signature (true), of node's verify of it, and of
// tampered ones (a bit flipped in R, in S, in the message, in the public key;
// the message one byte shorter or longer; S + L, a non-canonical S): each must
// agree with node.verify. Prints a summary, and the first few differences.

import { createPrivateKey, createPublicKey, sign as nodeSign, verify as nodeVerify } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { exposeInternals } from '../wasm-info.ts'

const args = process.argv.slice(2)
const path = args[0]
function opt(name: string, def: number): number {
  const i = args.indexOf(name)
  return i >= 0 ? Number(args[i + 1]) : def
}
const keys = opt('--keys', 20)
let state = BigInt(opt('--seed', 1)) | 1n
const maxLen = opt('--max-len', 1200)
const json = args.includes('--json')

function rand32(): number {
  // xorshift64*
  state ^= state >> 12n
  state ^= (state << 25n) & 0xffffffffffffffffn
  state ^= state >> 27n
  return Number(((state * 0x2545f4914f6cdd1dn) & 0xffffffffffffffffn) >> 32n)
}
function bytes(n: number): Uint8Array {
  const b = new Uint8Array(n)
  for (let i = 0; i < n; i++) b[i] = rand32() & 255
  return b
}
const hex = (b: Uint8Array) => Buffer.from(b).toString('hex')
const unhex = (s: string) => new Uint8Array(Buffer.from(s, 'hex'))

const wasm = exposeInternals(new Uint8Array(readFileSync(path)), { memory: true, globals: false }).bytes
const { instance } = await WebAssembly.instantiate(wasm, {})
const ex = instance.exports as Record<string, any>
const mem = ex.memory ?? ex.__oracle_memory
const view = () => new Uint8Array(mem.buffer)

// The host's area, well past the module's data (which ends below 8 KiB).
const PUB = 40960
const PRIV = PUB + 32
const SIG = PUB + 64
const MSG = PUB + 128

function put(at: number, b: Uint8Array) {
  view().set(b, at)
}
function get(at: number, n: number): Uint8Array {
  return view().slice(at, at + n)
}
function derive(priv: Uint8Array): Uint8Array {
  put(PRIV, priv)
  ex['derive-pubkey'](PUB, PRIV)
  return get(PUB, 32)
}
function wsign(msg: Uint8Array, priv: Uint8Array, pub: Uint8Array): Uint8Array {
  put(PRIV, priv)
  put(PUB, pub)
  put(MSG, msg)
  ex.sign(SIG, MSG, msg.length, PRIV, PUB)
  return get(SIG, 64)
}
function wverify(sig: Uint8Array, msg: Uint8Array, pub: Uint8Array): boolean | string {
  put(SIG, sig)
  put(PUB, pub)
  put(MSG, msg)
  try {
    return ex.verify(SIG, MSG, msg.length, PUB) !== 0
  } catch (e) {
    return `trap: ${(e as Error).message}`
  }
}

const pkcs8 = (seed: Uint8Array) => createPrivateKey({ key: Buffer.concat([unhex('302e020100300506032b657004220420'), seed]), format: 'der', type: 'pkcs8' })
const spki = (pub: Uint8Array) => createPublicKey({ key: Buffer.concat([unhex('302a300506032b6570032100'), pub]), format: 'der', type: 'spki' })
function npub(seed: Uint8Array): Uint8Array {
  const der = createPublicKey(pkcs8(seed)).export({ format: 'der', type: 'spki' }) as Buffer
  return new Uint8Array(der.subarray(der.length - 32))
}
const nsign = (msg: Uint8Array, seed: Uint8Array) => new Uint8Array(nodeSign(null, msg, pkcs8(seed)))
function nverify(sig: Uint8Array, msg: Uint8Array, pub: Uint8Array): boolean {
  try {
    return nodeVerify(null, msg, spki(pub), sig)
  } catch {
    return false // a public key node cannot decode
  }
}

const L = (1n << 252n) + 27742317777372353535851937790883648493n
function addL(s: Uint8Array): Uint8Array {
  let v = 0n
  for (let i = 31; i >= 0; i--) v = (v << 8n) | BigInt(s[i])
  v += L
  const out = new Uint8Array(32)
  for (let i = 0; i < 32; i++) {
    out[i] = Number(v & 255n)
    v >>= 8n
  }
  return v === 0n ? out : s // S + L must still fit 256 bits
}

const lengths = new Set<number>()
for (let n = 0; n <= 130; n++) lengths.add(n)
for (const edge of [239, 240, 255, 256, 383, 384, 447, 448, 449, 479, 480, 481, 511, 512, 513, 1000, 1023, 1024, 1025]) lengths.add(edge)
for (let i = 0; i < 40; i++) lengths.add(rand32() % (maxLen + 1))
const lens = [...lengths].filter(n => n <= maxLen).sort((a, b) => a - b)

const problems: string[] = []
let checks = 0
const bad = new Map<string, { n: number; lens: Set<number> }>()
function fail(kind: string, len: number, detail: string) {
  const b = bad.get(kind) ?? { n: 0, lens: new Set<number>() }
  b.n++
  b.lens.add(len)
  bad.set(kind, b)
  if (problems.length < 12) problems.push(`${kind} (len ${len}): ${detail}`)
}
function spans(s: Set<number>): string {
  const v = [...s].sort((a, b) => a - b)
  const out: string[] = []
  for (let i = 0; i < v.length; ) {
    let j = i
    while (j + 1 < v.length && v[j + 1] === v[j] + 1) j++
    out.push(i === j ? `${v[i]}` : `${v[i]}-${v[j]}`)
    i = j + 1
  }
  return out.join(',')
}

// RFC 8032 section 7.1, tests 1 to 3 and 1024 (as test-vectors/generate-ed25519.ts has them)
const rfc = [
  ['9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60', ''],
  ['4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb', '72'],
  ['c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7', 'af82'],
  [
    'f5e5767cf153319517630f226876b86c8160cc583bc013744c6bf255f5cc0ee5',
    '08b8b2b733424243760fe426a4b54908632110a66c2f6591eabd3345e3e4eb98fa6e264bf09efe12ee50f8f54e9f77b1e355f6c50544e23fb1433ddf7397b970b6764c1fd759240' +
      '55f3d24d0e2f76c6e8d4b3a20e1470d62970029d67cb13db9e8cdea31ef07cb6acf28737b0baa6e544465c5de5f32e3cfe9d38db3eea3bd3bfa2f7e2a0124a7488ee2aa397ac19f' +
      'f6aadeedb2e67a927985fe7ecb5babf32d8e1475',
  ],
]
const seeds: Uint8Array[] = rfc.map(r => unhex(r[0]))
for (let k = 0; k < keys; k++) seeds.push(bytes(32))

for (const [si, seed] of seeds.entries()) {
  const pub = derive(seed)
  checks++
  if (hex(pub) !== hex(npub(seed))) fail('pubkey', 0, `seed ${hex(seed)}: ${hex(pub)} vs ${hex(npub(seed))}`)
  const own = si < rfc.length ? [unhex(rfc[si][1])] : []
  const msgs = [...own, ...lens.filter((_, i) => si < rfc.length || i % 3 === si % 3).map(n => bytes(n))]
  for (const msg of msgs) {
    const sig = wsign(msg, seed, pub)
    const want = nsign(msg, seed)
    checks++
    if (hex(sig) !== hex(want)) fail('sign', msg.length, `seed ${hex(seed).slice(0, 16)}..`)
    // The module's verify must agree with node's on the good signature and on each tampered one.
    const flip = (b: Uint8Array, bit: number) => {
      const c = b.slice()
      c[bit >> 3] ^= 1 << (bit & 7)
      return c
    }
    const cases: [string, Uint8Array, Uint8Array, Uint8Array][] = [
      ['good', want, msg, pub],
      ['R bit', flip(want, rand32() % 256), msg, pub],
      ['S bit', flip(want, 256 + (rand32() % 253)), msg, pub],
      ['S + L', Buffer.concat([want.subarray(0, 32), addL(want.subarray(32))]), msg, pub],
      ['pub bit', want, msg, flip(pub, rand32() % 255)],
    ]
    if (msg.length > 0) {
      cases.push(['msg bit', want, flip(msg, rand32() % (msg.length * 8)), pub])
      cases.push(['msg shorter', want, msg.subarray(0, msg.length - 1), pub])
    }
    cases.push(['msg longer', want, Buffer.concat([msg, new Uint8Array([rand32() & 255])]), pub])
    for (const [name, s, m, p] of cases) {
      const got = wverify(s, m, p)
      const exp = nverify(s, m, p)
      checks++
      if (got !== exp) fail(`verify ${name}`, m.length, `module ${got}, node ${exp}`)
    }
  }
}

const summary = { checks, mismatches: Object.fromEntries([...bad].map(([k, b]) => [k, { n: b.n, lengths: spans(b.lens) }])), lengths: `${lens.length} lengths up to ${maxLen}`, keys: seeds.length }
if (json) console.log(JSON.stringify({ ...summary, problems }))
else {
  console.log(`${path}: ${checks} checks, ${seeds.length} keys (${rfc.length} RFC 8032), ${summary.lengths}`)
  if (bad.size === 0) console.log('all agree with node:crypto')
  else {
    for (const [k, b] of [...bad].sort()) console.log(`  ${b.n} x ${k}, message lengths ${spans(b.lens)}`)
    for (const p of problems) console.log(`  e.g. ${p}`)
  }
}
process.exit(bad.size === 0 ? 0 : 1)
