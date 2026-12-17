// Checks arithmetic on u8, i8, u16 and i16 against BigInt. Inside an
// expression a narrow value may carry stale high bits, normalized only where
// they are read: random expression trees are compiled and run through every
// operation that reads them (a return, a widening, a comparison, a local, a
// call argument, a store and its load, a compound assignment, an index), and
// compared with the same computed in BigInt, normalized after every step.
import { describe, expect, test } from 'bun:test'
import { mkdtemp, writeFile } from 'fs/promises'
import { tmpdir } from 'os'
import { join } from 'path'
import { instantiate } from './test-utils'

type Ty = 'u8' | 'i8' | 'u16' | 'i16' | 'u32' | 'i32' | 'u64' | 'i64'
const NARROW: Ty[] = ['u8', 'i8', 'u16', 'i16']
const WIDER: Ty[] = ['u32', 'i32', 'u64', 'i64']
const BITS: Record<Ty, number> = { u8: 8, i8: 8, u16: 16, i16: 16, u32: 32, i32: 32, u64: 64, i64: 64 }
const signed = (t: Ty) => t[0] === 'i'
const norm = (v: bigint, t: Ty) => (signed(t) ? BigInt.asIntN(BITS[t], v) : BigInt.asUintN(BITS[t], v))
const narrow = (t: Ty) => BITS[t] < 32

// An expression in source and its value for given a, b and c
interface Expr {
  src: string
  ev: (env: bigint[]) => bigint
}

function rng(seed: number) {
  let x = seed >>> 0 || 1
  return (n: number) => {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    return (x >>> 0) % n
  }
}

function generator(random: (n: number) => number) {
  const pick = <T>(xs: readonly T[]): T => xs[random(xs.length)]
  const constant = (t: Ty): Expr => {
    const bits = BITS[t]
    const choices = [0n, 1n, 3n, 7n, (1n << BigInt(bits - 1)) - 1n, BigInt(random(1 << Math.min(bits, 16)))]
    if (signed(t)) choices.push(-1n, -(1n << BigInt(bits - 1)), -BigInt(random(100)))
    const v = norm(pick(choices), t)
    return { src: `(${v}:${t})`, ev: () => v }
  }
  const leaf = (t: Ty, home: Ty): Expr => {
    if (random(4) === 0) return constant(t)
    const i = random(3)
    const name = 'abc'[i]
    // A parameter of another type is cast to this one
    return t === home ? { src: name, ev: (env) => env[i] } : { src: `(${name} as ${t})`, ev: (env) => norm(env[i], t) }
  }
  const gen = (t: Ty, depth: number, home: Ty): Expr => {
    if (depth === 0 || random(5) === 0) return leaf(t, home)
    const sub = () => gen(t, depth - 1, home)
    const kind = random(narrow(t) ? 12 : 8)
    switch (kind) {
      case 0: case 1: case 2: case 3: {
        const op = pick(['+', '-', '*', '&', '|', '^'] as const)
        const l = sub()
        const r = sub()
        const f = { '+': (x: bigint, y: bigint) => x + y, '-': (x: bigint, y: bigint) => x - y, '*': (x: bigint, y: bigint) => x * y,
          '&': (x: bigint, y: bigint) => x & y, '|': (x: bigint, y: bigint) => x | y, '^': (x: bigint, y: bigint) => x ^ y }[op]
        return { src: `(${l.src} ${op} ${r.src})`, ev: (env) => norm(f(l.ev(env), r.ev(env)), t) }
      }
      case 4: {
        const op = pick(['-', '~'] as const)
        const o = sub()
        if (op === '-' && !signed(t)) return { src: `(${o.src} ^ ${o.src})`, ev: () => 0n }
        return { src: `(${op}${o.src})`, ev: (env) => norm(op === '-' ? -o.ev(env) : ~o.ev(env), t) }
      }
      case 5: case 6: {
        // A cast through another type: a narrower or same-width one keeps
        // low bits, a wider one reads them all.
        const via = pick([...NARROW, ...WIDER].filter((u) => u !== t))
        const inner = gen(via, depth - 1, home)
        return { src: `(${inner.src} as ${t})`, ev: (env) => norm(inner.ev(env), t) }
      }
      case 7: {
        const op = pick(['==', '<', '!=', '>='] as const)
        const l = sub()
        const r = sub()
        const f = { '==': (x: bigint, y: bigint) => x === y, '<': (x: bigint, y: bigint) => x < y,
          '!=': (x: bigint, y: bigint) => x !== y, '>=': (x: bigint, y: bigint) => x >= y }[op]
        return { src: `((${l.src} ${op} ${r.src}) as ${t})`, ev: (env) => (f(l.ev(env), r.ev(env)) ? 1n : 0n) }
      }
      case 8: case 9: {
        // A shift: wasm takes the count mod 32
        const op = pick(['<<', '>>'] as const)
        const l = sub()
        const literal = random(2) === 0
        const r = literal ? (() => { const k = BigInt(random(BITS[t])); return { src: `${k}`, ev: () => k } })() : sub()
        const count = (env: bigint[]) => BigInt.asUintN(32, r.ev(env)) % 32n
        return {
          src: `(${l.src} ${op} ${r.src})`,
          ev: (env) => norm(op === '<<' ? l.ev(env) << count(env) : l.ev(env) >> count(env), t),
        }
      }
      default: {
        // Division and remainder, by a divisor that is never zero
        const op = pick(['/', '%'] as const)
        const l = sub()
        const r = sub()
        const d = (env: bigint[]) => r.ev(env) | 1n
        return {
          src: `(${l.src} ${op} (${r.src} | (1:${t})))`,
          ev: (env) => norm(op === '/' ? l.ev(env) / norm(d(env), t) : l.ev(env) % norm(d(env), t), t),
        }
      }
    }
  }
  return gen
}

const COUNT = 40
const INDEX_AT = 4096
const CELL_AT = 64

// A module of COUNT random expressions in `t`, each behind every observer
function moduleOf(t: Ty, exprs: Expr[]): string {
  const wide = signed(t) ? 'i32' : 'u32'
  const params = `a: ${t}, b: ${t}, c: ${t}`
  const lines = [
    'export "mem" memory 2',
    `func take(x: ${t}) -> i64 => x`,
  ]
  exprs.forEach((e, i) => {
    lines.push(`export func ret${i}(${params}) -> ${t} => ${e.src}`)
    lines.push(`export func wide${i}(${params}) -> ${wide} => ${e.src}`)
    lines.push(`export func long${i}(${params}) -> i64 => ${e.src}`)
    lines.push(`export func cmp${i}(${params}, k: ${t}) -> i32 => ((${e.src} == k) as i32) + ((${e.src} < k) as i32) * 2`)
    lines.push(`export func arg${i}(${params}) -> i64 => take(${e.src})`)
    lines.push(`export func local${i}(${params}) -> i64 {\n  let x = ${e.src}\n  return x\n}`)
    lines.push(`export func step${i}(${params}) -> i64 {\n  let x = a\n  x ${stepOf(i)}= ${e.src}\n  return x\n}`)
    lines.push(`export func store${i}(${params}) -> i64 {\n  let p = (${CELL_AT}:u32) as [*]mut ${t}\n  p[0] = ${e.src}\n  return p[0]\n}`)
    lines.push(`export func add${i}(${params}) -> i64 {\n  let p = (${CELL_AT}:u32) as [*]mut ${t}\n  p[0] = a\n  p[0] ${stepOf(i)}= ${e.src}\n  return p[0]\n}`)
    if (!signed(t)) lines.push(`export func index${i}(${params}) -> u8 {\n  let p = (${INDEX_AT}:u32) as [*]u8\n  return p[${e.src}]\n}`)
  })
  return lines.join('\n')
}

const pattern = (i: number) => (i * 7 + 3) & 255

// The compound assignment each expression is given to, in turn
const STEPS = ['+', '-', '*', '&', '|', '^', '<<', '>>'] as const
const stepOf = (i: number) => STEPS[i % STEPS.length]
function stepped(i: number, x: bigint, v: bigint, t: Ty): bigint {
  const count = BigInt.asUintN(32, v) % 32n
  switch (stepOf(i)) {
    case '+': return norm(x + v, t)
    case '-': return norm(x - v, t)
    case '*': return norm(x * v, t)
    case '&': return norm(x & v, t)
    case '|': return norm(x | v, t)
    case '^': return norm(x ^ v, t)
    case '<<': return norm(x << count, t)
    case '>>': return norm(x >> count, t)
  }
}

for (const t of NARROW) {
  describe(`${t} expressions`, async () => {
    const random = rng(BITS[t] * 31 + (signed(t) ? 7 : 0))
    const gen = generator(random)
    const exprs = Array.from({ length: COUNT }, () => gen(t, 4, t))
    const dir = await mkdtemp(join(tmpdir(), 'ents-narrow-'))
    const file = join(dir, `${t}.ents`)
    await writeFile(file, moduleOf(t, exprs))
    const { exports } = await instantiate(file)
    const bytes = new Uint8Array((exports.mem as WebAssembly.Memory).buffer)
    // Anything an index reads past the table differs from what it holds
    bytes.fill(0xee)
    for (let i = 0; i < (1 << BITS[t]); i++) bytes[INDEX_AT + i] = pattern(i)

    const bits = BITS[t]
    const edges = [0n, 1n, -1n, (1n << BigInt(bits - 1)) - 1n, 1n << BigInt(bits - 1), (1n << BigInt(bits)) - 1n, 2n, 3n]
    const inputs: bigint[][] = []
    for (const a of edges) for (const b of [0n, 1n, -1n, 3n]) inputs.push([a, b, -1n].map((v) => norm(v, t)))
    for (let n = 0; n < 60; n++) inputs.push([0, 1, 2].map(() => norm(BigInt(random(1 << 16)), t)))

    test('each expression gives its value wherever it is read', () => {
      const failures: string[] = []
      const call = (name: string, args: bigint[]) => (exports[name] as Function)(...args.map(Number))
      exprs.forEach((e, i) => {
        for (const env of inputs) {
          const v = e.ev(env)
          const check = (what: string, got: unknown, want: unknown) => {
            if (got !== want && failures.length < 20) failures.push(`${what}${i}(${env.join(', ')}) = ${got}, not ${want}: ${e.src}`)
          }
          check('ret', call(`ret${i}`, env), Number(v))
          check('wide', call(`wide${i}`, env), Number(v))
          check('long', call(`long${i}`, env), v)
          for (const k of [v, norm(v + 1n, t), norm(v - 1n, t)]) {
            check('cmp', call(`cmp${i}`, [...env, k]), (v === k ? 1 : 0) + (v < k ? 2 : 0))
          }
          check('arg', call(`arg${i}`, env), v)
          check('local', call(`local${i}`, env), v)
          check('step', call(`step${i}`, env), stepped(i, env[0], v, t))
          check('store', call(`store${i}`, env), v)
          check('add', call(`add${i}`, env), stepped(i, env[0], v, t))
          if (!signed(t)) check('index', call(`index${i}`, env), pattern(Number(v)))
        }
      })
      expect(failures).toEqual([])
    })
  })
}
