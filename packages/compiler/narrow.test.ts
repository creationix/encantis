// Checks arithmetic on u8, i8, u16 and i16 against BigInt. Inside an
// expression a narrow value may carry stale high bits, normalized only where
// they are read: random expression trees are compiled and run through every
// operation that reads them (a return, a widening, a comparison, a local, a
// call argument, a store and its load, a compound assignment, an index), and
// compared with the same computed in BigInt, normalized after every step.
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, wasmOfWat, watOfSource } from './test-utils'

const errorsOf = (source: string) => {
  const { module, errors } = parse(source)
  return module && errors.length === 0 ? typecheck(module).errors.map((e) => e.message) : errors.map((e) => e.message)
}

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
  constant?: boolean // it reads no parameter
}

// An operation in `t`. One on constants does not wrap (reference 4.1): where
// its number does not fit, what it would wrap to is written.
function step(t: Ty, src: string, exact: (env: bigint[]) => bigint, ...of: Expr[]): Expr {
  const constant = of.every((e) => e.constant)
  const wraps = constant && norm(exact([]), t) !== exact([])
  return { src: wraps ? `(${norm(exact([]), t)}:${t})` : src, ev: (env) => norm(exact(env), t), constant }
}

// A constant count that is negative, or not below the width of `t`, is refused
// (reference 4.2). Known only at run time it is taken by its low bits: so it
// is given through `z`, a parameter that is 0, and the constant is kept among
// the `refused`.
const isCount = (t: Ty, e: Expr) => !e.constant || (e.ev([]) >= 0n && e.ev([]) < BigInt(BITS[t]))
const conversion = (from: Ty, to: Ty) => (BITS[from] === 64 && BITS[to] < 64 ? 'to' : 'as')
const atRunTime = (t: Ty, e: Expr, home: Ty): Expr =>
  isCount(t, e) ? e : { src: `(${e.src} | ${t === home ? 'z' : `(z ${conversion(home, t)} ${t})`})`, ev: () => e.ev([]) }
const refusal = (t: Ty, count: bigint) =>
  `shift count ${count} is ${count < 0n ? 'negative' : `not below the width of ${t}, ${BITS[t]} bits`}`
interface Refused {
  src: string
  count: bigint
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

function generator(random: (n: number) => number, refused: Map<Ty, Refused[]>) {
  const pick = <T>(xs: readonly T[]): T => xs[random(xs.length)]
  const constant = (t: Ty): Expr => {
    const bits = BITS[t]
    const choices = [0n, 1n, 3n, 7n, (1n << BigInt(bits - 1)) - 1n, BigInt(random(1 << Math.min(bits, 16)))]
    if (signed(t)) choices.push(-1n, -(1n << BigInt(bits - 1)), -BigInt(random(100)))
    const v = norm(pick(choices), t)
    return { src: `(${v}:${t})`, ev: () => v, constant: true }
  }
  const leaf = (t: Ty, home: Ty): Expr => {
    if (random(4) === 0) return constant(t)
    const i = random(3)
    const name = 'abc'[i]
    // A parameter of another type is cast to this one
    return t === home ? { src: name, ev: (env) => env[i] } : { src: `(${name} ${conversion(home, t)} ${t})`, ev: (env) => norm(env[i], t) }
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
        return step(t, `(${l.src} ${op} ${r.src})`, (env) => f(l.ev(env), r.ev(env)), l, r)
      }
      case 4: {
        const op = pick(['-', '~'] as const)
        const o = sub()
        if (op === '-' && !signed(t)) return { src: `(${o.src} ^ ${o.src})`, ev: () => 0n, constant: o.constant }
        if (op === '~') return { src: `(~${o.src})`, ev: (env) => norm(~o.ev(env), t), constant: o.constant }
        return step(t, `(-${o.src})`, (env) => -o.ev(env), o)
      }
      case 5: case 6: {
        // A cast through another type: a narrower or same-width one keeps
        // low bits, a wider one reads them all.
        const via = pick([...NARROW, ...WIDER].filter((u) => u !== t))
        const inner = gen(via, depth - 1, home)
        return { src: `(${inner.src} ${conversion(via, t)} ${t})`, ev: (env) => norm(inner.ev(env), t), constant: inner.constant }
      }
      case 7: {
        const op = pick(['==', '<', '!=', '>='] as const)
        const l = sub()
        const r = sub()
        const f = { '==': (x: bigint, y: bigint) => x === y, '<': (x: bigint, y: bigint) => x < y,
          '!=': (x: bigint, y: bigint) => x !== y, '>=': (x: bigint, y: bigint) => x >= y }[op]
        return { src: `((${l.src} ${op} ${r.src}) as ${t})`, ev: (env) => (f(l.ev(env), r.ev(env)) ? 1n : 0n), constant: l.constant && r.constant }
      }
      case 8: case 9: {
        // A shift: wasm takes a count known at run time mod 32, and a
        // constant one is below the width (reference 4.2)
        const op = pick(['<<', '>>'] as const)
        const l = sub()
        const literal = random(2) === 0
        const r = literal ? (() => { const k = BigInt(random(BITS[t])); return { src: `${k}`, ev: () => k, constant: true } })() : sub()
        const given = atRunTime(t, r, home)
        if (given !== r) refused.set(t, [...(refused.get(t) ?? []), { src: `${l.src} ${op} ${r.src}`, count: r.ev([]) }])
        const count = (env: bigint[]) => BigInt.asUintN(32, r.ev(env)) % 32n
        return step(t, `(${l.src} ${op} ${given.src})`, (env) => (op === '<<' ? l.ev(env) << count(env) : l.ev(env) >> count(env)), l, given)
      }
      default: {
        // Division and remainder, by a divisor that is never zero
        const op = pick(['/', '%'] as const)
        const l = sub()
        const r = sub()
        const d = (env: bigint[]) => r.ev(env) | 1n
        return step(t, `(${l.src} ${op} (${r.src} | (1:${t})))`, (env) => (op === '/' ? l.ev(env) / norm(d(env), t) : l.ev(env) % norm(d(env), t)), l, r)
      }
    }
  }
  return gen
}

const COUNT = 40
const INDEX_AT = 4096
const CELL_AT = 64

const paramsOf = (t: Ty) => `a: ${t}, b: ${t}, c: ${t}, z: ${t}`

// A module of COUNT random expressions in `t`, each behind every observer
function moduleOf(t: Ty, exprs: Expr[]): string {
  const wide = signed(t) ? 'i32' : 'u32'
  const params = paramsOf(t)
  const lines = [
    'export "mem" memory 2',
    `func take(x: ${t}) -> i64 => x`,
  ]
  const steps = (i: number, e: Expr) => (isShift(i) ? atRunTime(t, e, t) : e).src
  exprs.forEach((e, i) => {
    lines.push(`export func ret${i}(${params}) -> ${t} => ${e.src}`)
    lines.push(`export func wide${i}(${params}) -> ${wide} => ${e.src}`)
    lines.push(`export func long${i}(${params}) -> i64 => ${e.src}`)
    lines.push(`export func cmp${i}(${params}, k: ${t}) -> i32 => ((${e.src} == k) as i32) + ((${e.src} < k) as i32) * 2`)
    lines.push(`export func arg${i}(${params}) -> i64 => take(${e.src})`)
    lines.push(`export func local${i}(${params}) -> i64 {\n  let x = ${e.src}\n  return x\n}`)
    lines.push(`export func step${i}(${params}) -> i64 {\n  let x = a\n  x ${stepOf(i)}= ${steps(i, e)}\n  return x\n}`)
    lines.push(`export func store${i}(${params}) -> i64 {\n  let p = (${CELL_AT}:u32) as [*]mut ${t}\n  p[0] = ${e.src}\n  return p[0]\n}`)
    lines.push(`export func add${i}(${params}) -> i64 {\n  let p = (${CELL_AT}:u32) as [*]mut ${t}\n  p[0] = a\n  p[0] ${stepOf(i)}= ${steps(i, e)}\n  return p[0]\n}`)
    if (!signed(t)) lines.push(`export func index${i}(${params}) -> u8 {\n  let p = (${INDEX_AT}:u32) as [*]u8\n  return p[${e.src}]\n}`)
  })
  return lines.join('\n')
}

const pattern = (i: number) => (i * 7 + 3) & 255

// The compound assignment each expression is given to, in turn
const STEPS = ['+', '-', '*', '&', '|', '^', '<<', '>>'] as const
const stepOf = (i: number) => STEPS[i % STEPS.length]
const isShift = (i: number) => stepOf(i) === '<<' || stepOf(i) === '>>'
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
    const refused = new Map<Ty, Refused[]>()
    const gen = generator(random, refused)
    const exprs = Array.from({ length: COUNT }, () => gen(t, 4, t))
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(moduleOf(t, exprs)))
    const { exports } = instance
    const bytes = new Uint8Array((exports.mem as WebAssembly.Memory).buffer)
    // Anything an index reads past the table differs from what it holds
    bytes.fill(0xee)
    for (let i = 0; i < (1 << BITS[t]); i++) bytes[INDEX_AT + i] = pattern(i)

    const bits = BITS[t]
    const edges = [0n, 1n, -1n, (1n << BigInt(bits - 1)) - 1n, 1n << BigInt(bits - 1), (1n << BigInt(bits)) - 1n, 2n, 3n]
    const inputs: bigint[][] = []
    for (const a of edges) for (const b of [0n, 1n, -1n, 3n]) inputs.push([a, b, -1n, 0n].map((v) => norm(v, t)))
    for (let n = 0; n < 60; n++) inputs.push([...[0, 1, 2].map(() => norm(BigInt(random(1 << 16)), t)), 0n])

    test('a constant shift count out of range is refused', () => {
      // The counts met in the expressions, then each kind in this type
      const all = [...refused].flatMap(([of, uses]) => uses.map((use) => ({ of, ...use })))
      for (const count of [BigInt(bits), BigInt(bits + 1), 32n, norm(-1n, t), norm(1n << BigInt(bits - 1), t)]) {
        for (const op of ['<<', '>>']) all.push({ of: t, src: `a ${op} (${count}:${t})`, count })
      }
      for (const { of, src, count } of all) {
        expect({ src, errors: errorsOf(`export func f(${paramsOf(t)}) -> ${of} => ${src}`) }).toEqual({ src, errors: [refusal(of, count)] })
      }
      for (const e of exprs) {
        if (isCount(t, e)) continue
        for (const op of ['<<', '>>']) {
          expect(errorsOf(`export func f(${paramsOf(t)}) -> ${t} {\n  let x = a\n  x ${op}= ${e.src}\n  return x\n}`)).toEqual([refusal(t, e.ev([]))])
        }
      }
    })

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

// The second function in each pair keeps a narrow local between the two
// operations, so that the original i32 instructions run as a reference.
for (const t of [...NARROW, 'i32', 'u32'] as const) {
  describe(`${t} straight to or from a 64-bit register`, async () => {
    const wat = watOfSource(`
      export "mem" memory 1
      type Cell = (tag: u8, n: ${t})
      export func read(p: *Cell) -> i64 => p.n
      export func read_local(p: *Cell) -> i64 {
        let n = p.n
        return n
      }
      export func write(p: *mut Cell, x: u64) { p.n = x to ${t} }
      export func write_local(p: *mut Cell, x: u64) {
        let n = x to ${t}
        p.n = n
      }
      export func convert(x: i64) -> i64 => x to ${t}
      export func convert_local(x: i64) -> i64 {
        let n = x to ${t}
        return n
      }
    `)
    const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat))
    const { read, read_local, write, write_local, convert, convert_local } = instance.exports as Record<string, Function>
    const memory = new DataView((instance.exports.mem as WebAssembly.Memory).buffer)
    const bits = BITS[t]
    const sign = 1n << BigInt(bits - 1)
    const edges = [0n, 1n, -1n, sign - 1n, sign, -sign, -sign - 1n, 2n * sign - 1n, 2n * sign,
      0x1234567887654321n, -(1n << 63n), (1n << 63n) - 1n, (1n << 64n) - 1n]

    test('a packed field loads with its own sign, even into i64', () => {
      expect(wat).toContain(`(i64.load${bits}_${signed(t) ? 's' : 'u'} offset=1 (local.get $p))`)
      for (const x of edges) {
        memory.setBigUint64(65, x, true)
        expect(read(64)).toBe(read_local(64))
        expect(read(64)).toBe(norm(x, t))
      }
    })

    test('a store changes only the field bytes', () => {
      expect(wat).toContain(`(i64.store${bits} offset=1 (local.get $p) (local.get $x))`)
      for (const x of edges) {
        memory.setBigUint64(64, 0xaaaaaaaaaaaaaaaan)
        memory.setBigUint64(80, 0xaaaaaaaaaaaaaaaan)
        write(64, x)
        write_local(80, x)
        expect(memory.getBigUint64(64)).toBe(memory.getBigUint64(80))
      }
    })

    test('a conversion keeps the low bits and extends them', () => {
      const instruction = signed(t) ? `(i64.extend${bits}_s (local.get $x))`
        : bits === 32 ? '(i64.extend_i32_u (i32.wrap_i64 (local.get $x)))'
        : `(i64.and (local.get $x) (i64.const ${2 ** bits - 1}))`
      expect(wat).toContain(instruction)
      for (const x of edges) {
        expect(convert(x)).toBe(convert_local(x))
        expect(convert(x)).toBe(norm(x, t))
      }
    })
  })
}

test('a dereference, an index and a slice element keep their addresses', () => {
  const wat = watOfSource(`
    memory 1
    func deref(p: *i32) -> i64 => p.*
    func at(xs: *[4]i16, i: u32#4) -> i64 => xs[i]
    func element(s: []u8, i: u32) -> u64 => s.ptr[i] as u64
    func put(s: []mut u8, i: u32, v: i64) { s.ptr[i] = v to u8 }
  `)
  expect(wat).toContain('(i64.load32_s (local.get $p))')
  expect(wat).toContain('(i64.load16_s (i32.add (local.get $xs) (i32.mul (local.get $i) (i32.const 2))))')
  expect(wat).toContain('(i64.load8_u (i32.add (local.get $s_ptr) (local.get $i)))')
  expect(wat).toContain('(i64.store8 (i32.add (local.get $s_ptr) (local.get $i)) (local.get $v))')
})

test('arithmetic and a wider store still see the narrow value', () => {
  const wat = watOfSource(`
    memory 1
    func add(p: *u8) -> u64 => p.* + 1
    func change(x: i64) -> i64 => (x to i8) + 1
    func keep(p: *mut u16, x: u64) { p.* = x to u8 }
  `)
  expect(wat).toContain('(i32.add (i32.load8_u (local.get $p))')
  expect(wat).toContain('(i32.extend8_s (i32.add (i32.wrap_i64 (local.get $x))')
  expect(wat).toContain('(i32.store16 (local.get $p) (i32.and (i32.wrap_i64 (local.get $x)) (i32.const 255)))')
})
