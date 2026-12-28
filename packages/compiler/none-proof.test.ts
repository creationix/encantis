// A comparison with none resolves an optional held in a local, up to its next
// write (reference 2.5)

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, watOfSource } from './test-utils'

const TYPES = `export memory
type Node = (next: ?*Node, v: u32)
global g: ?*Node = none
func look(p: *Node) -> u32 => p.v
`
const errs = (source: string) => typecheck(parse(source).module!, { source }).errors.map((e) => e.message)
const refused = (what: string, why = '') => `cannot use ${what}: it may be none — resolve it with 'if let' or '??' first${why}`

describe('what a comparison with none resolves', () => {
  const ACCEPTED: [what: string, body: string][] = [
    ['after a guard', 'return 0 when p == none  return p.v'],
    ['after a guard, none first', 'return 0 when none == p  return p.v'],
    ['after an if that leaves', 'if p == none { return 0 }  return p.v'],
    ['in the branch', 'if p != none { return p.v }  return 0'],
    ['in the else', 'if p == none { return 0 } else { return p.v }'],
    ['in a later elif', 'if p == none { return 0 } elif p.v == 1 { return 1 } else { return p.v }'],
    ['of a value that is negated', 'return 0 when !(p != none)  return p.v'],
    ['in the condition itself', 'return 1 when p != none && p.v == 3  return 0 when p == none || p.v == 4  return p.v'],
    ['in the value of its return', 'return p.v when p != none  return 0'],
    ['of two', 'return 0 when p == none || q == none  return p.v + q.v'],
    ['after an assert', 'assert p != none  return p.v'],
    ['in a while and after one', 'while p != none && p.v > 2 { p = p.next }  while p == none { p = q  return 0 when p == none }  return p.v'],
    ['after an if whose branches all leave where it is none', 'if q == p { return 0 when p == none  return p.v } elif p == none { return 1 }  return p.v'],
    ['a part of a struct', 'let t = (p, q)  return 0 when t.0 == none  return t.0.v'],
    ['an element of an array', 'let t = [p, q]  return 0 when t[1] == none  return t[1].v'],
    ['given to a function', 'return 0 when p == none  return look(p)'],
    ['read by a nested function', 'return 0 when p == none  func in_it() -> u32 => p.v  return in_it()'],
    ['read by a deferred call', 'return 0 when p == none  defer look(p)  return 1'],
  ]
  for (const [what, body] of ACCEPTED) test(what, () => expect(errs(`${TYPES}func f(p: ?*Node, q: ?*Node) -> u32 { ${body} }`)).toEqual([]))

  test('a slice, a many-pointer, a named optional and a generic', () => {
    expect(errs(`type Name = []u8
func a(s: ?[]u8) -> u32 { return 0 when s == none  return s.len + (s[0] ?? 0) }
func b(s: ?[]mut u8) { if s != none { s[..] = 0  for &x in s { x.* = 1 } } }
func c(p: ?[*]u8) -> u8 { return 0 when p == none  return p[1] }
func d(s: ?Name) -> u32 { return 0 when s == none  return s.len }
func e(comptime T: type, p: ?*T, d: T) -> T { return d when p == none  return p.* }
func f(p: ?*u32) -> u32 => e(p, 1)`)).toEqual([])
  })

  test('a part of an aggregate, which stays what it is as a whole', () => {
    expect(errs(`type Pair = (p: ?*u8, n: u32)
func a(t: Pair) -> Pair { assert t.p != none  let v = t.p.*  return t }
func b(xs: [1]?*u8) -> [1]?*u8 { assert xs[0] != none  let v = xs[0].*  return xs }
func c(t: (s: ?[]u8, n: u32)) -> u32 { return 0 when t.s == none  t.s.len = 1  return 1 }
func d(s: ?[]u8) -> u32 { return 0 when s == none  s.len = 1  return 1 }
func e(p: ?*u8, q: ?*u8) -> [2]?*u8 { assert p != none  return [p, q] }
func f(p: ?*u8) -> Pair { assert p != none  return (p, 1) }`)).toEqual([])
  })

  test('a compound assignment reads it before it writes it', () => {
    expect(errs('func f(p: ?[*]u8, n: u32) -> ?[*]u8 { assert p != none  p += n  return p }')).toEqual([])
    expect(errs('func f(t: (p: ?[*]u8, n: u32)) -> ?[*]u8 { assert t.p != none  t.p += 1  return t.p }')).toEqual([])
    expect(errs('func f(p: ?[*]u8) -> ?[*]u8 { p += 1  return p }')).toHaveLength(1)
    expect(errs('func f(p: ?[*]u8) -> u8 { assert p != none  p += 1  return p[0] }')).toHaveLength(1)
  })

  test('what its condition writes ends it, also where the value is written first', () => {
    const errors = (body: string) => errs(`func f(p: ?*u8, q: ?*u8) -> u8 { func update() -> bool { p = q  return true }  ${body}  return 0 }`).length
    expect(errors('if p != none && update() { return p.* }')).toBe(1)
    expect(errors('return p.* when p != none && update()')).toBe(1)
    expect(errors('return 1 when p == none || !update()  return p.*')).toBe(1)
    expect(errors('while p != none && update() { return p.* }')).toBe(1)
    expect(errors('assert p != none && update()  return p.*')).toBe(1)
  })

  test('a write of the address of a slice ends it, and one of its length does not', () => {
    const errors = (body: string) => errs(`func f(s: ?[]u8, e: []u8, t: (s: ?[]u8, n: u32)) -> u32 { assert s != none && t.s != none  ${body} }`)
    expect(errors('s.len -= 1  s.len -= 1  return s.len + t.s.len')).toEqual([])
    expect(errors('s.ptr = e.ptr  return s.len')).toEqual([refused('.len on ?[]u8', `. 's' was compared with none, but 's.ptr' is assigned on line 1: compare it again before this`)])
    expect(errors('t.s.ptr = e.ptr  return t.s.len')).toHaveLength(1)
    expect(errors('t.0.0 = e.ptr  return t.s.len')).toHaveLength(1)
    expect(errors('t.n = 1  return t.s.len')).toEqual([])
  })

  test('an element that a number of a generic picks', () => {
    const generic = (body: string) => errs(`func f(comptime i: u32, a: [2]?*u8) -> u8 { ${body} }\nfunc g(a: [2]?*u8) -> u8 => f(1, a)`)
    expect(generic('return 0 when a[i] == none  return a[i].*')).toEqual([])
    expect(generic('return 0 when a[1] == none  return a[i].*')).toEqual([])
    expect(generic('return 0 when a[i] == none  return a[1].*')).toEqual([])
    expect(generic('return 0 when a[0] == none  return a[i].*')).toHaveLength(1)
    expect(generic('return 0 when a[0] == none  return a[1].*')).toHaveLength(1)
    expect(generic('return a[i].*')).toHaveLength(1)
    expect(generic('assert a[0] != none  assert a[i] != none  return a[1].*')).toEqual([])
    expect(generic('assert a[i] != none  assert a[0] != none  return a[1].*')).toEqual([])
    expect(generic('if a[i] != none { } elif a[1] != none { } else { return 0 }  return a[1].*')).toEqual([])
    // what a let of one may be is an optional, for a number that picks another
    const other = (body: string) => errs(`func f(comptime i: u32#2, a: [2]?*u8) -> u8 { ${body} }\nfunc g(a: [2]?*u8) -> u8 => f(0, a)`)
    expect(other('assert a[i] != none  let b = a[1]  b = none  return 1 when b == none  return 0')).toEqual([])
    expect(other('assert a[i] != none  let b = a[i]  return b.*')).toEqual([])
    expect(other('assert a[i] != none  let b = a[1]  b = none  return b.*')).toHaveLength(1)
  })

  const REFUSED: [body: string, error: string][] = [
    ['return 0 when p != none  return p.v', refused('.v on ?*Node')],
    ['return 0 when p == none && q == none  return p.v', refused('.v on ?*Node')],
    ['if p != none || q != none { return p.v }  return 0', refused('.v on ?*Node')],
    ['if p != none { p = q }  return p.v', refused('.v on ?*Node')],
    ['return 0 when p == none  p = q  return p.v', refused('.v on ?*Node', `. 'p' was compared with none, but 'p' is assigned on line 5: compare it again before this`)],
    ['return 0 when p == none  func clear() { p = none }  clear()  return p.v', refused('.v on ?*Node', `. 'p' was compared with none, but 'p' is assigned on line 5: compare it again before this`)],
    ['return 0 when p == none  loop { return 1 when p.v == 1  p = q }', refused('.v on ?*Node', `. 'p' was compared with none, but the loop on line 5 assigns 'p': compare it again before this`)],
    ['return 0 when p == none  let r = p.next  return 0 when p.next == none  return p.next.v', refused('.v on ?*Node', `. A comparison with none doesn't resolve p.next, a place in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison, and compare that`)],
    ['return 0 when g == none  return g.v', refused('.v on ?*Node', `. A comparison with none doesn't resolve g, a global, since a call could change it: copy it to a local before the comparison, and compare that`)],
    ['return 0 when p == none  let r = p  r = q  return 1', `cannot assign ?*Node to *Node: it may be none — resolve it with 'if let' or '??' first. 'r' is a *Node, the type of what its let gives it, which is always there: for one that may be none, write let r: ?*Node = ...`],
  ]
  for (const [body, error] of REFUSED) test(`not ${body}`, () => expect(errs(`${TYPES}func f(p: ?*Node, q: ?*Node) -> u32 { ${body} }`)).toEqual([error]))

  test('it costs the comparison alone, and what it resolves is tested no more', () => {
    const wat = watOfSource(`${TYPES}export func f(p: ?*Node) -> u32 { return 0 when p == none  if let r = p { return r.v }  return (p ?? p).v }`)
    const f = wat.slice(wat.indexOf('(func $f '), wat.indexOf('(func $f%entry'))
    expect(f.match(/i32\.eqz|i32\.ne|i32\.eq\b|\(if/g)?.length).toBe(2)
  })
})

// Random functions that compare, assign and use three optionals. What the
// checker resolves is given to a function that counts the nones.
describe('what is resolved is there when it runs', () => {
  function program(seed: number): string {
    let state = seed
    const pick = (n: number) => {
      state = (state + 0x6d2b79f5) | 0
      let t = Math.imul(state ^ (state >>> 15), 1 | state)
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
      return ((t ^ (t >>> 14)) >>> 0) % n
    }
    const one = <T>(xs: readonly T[]) => xs[pick(xs.length)]
    const place = () => one(['p', 'q', 't.0', 't.1', 'p', 'q', 's', 't.2'])
    const slice = (at: string) => at === 's' || at === 't.2'
    const use = (at: string) => (slice(at) ? `use_slice(${at})` : `use(${at})`)
    // (an empty slice at address 0 is a none where an optional is wanted)
    const write = (at: string) => slice(at)
      ? one([`${at} = ${one(['s', 't.2', 'none', 'full', 'empty()'])}`, `if ${at} != none { ${at}.${one(['ptr = empty().ptr', 'ptr = empty().ptr', 'ptr = full.ptr', 'len = 2'])}  ${use(at)} }`, `if ${at} != none { ${at}.ptr = empty().ptr }`])
      : `${at} = ${one([one(['p', 'q', 't.0', 't.1']), 'none', 'cell', 'other(p)', 'g'])}`
    let nested = 0
    const cond = (depth = 0): string => {
      const c = pick(10)
      if (depth < 2 && c < 2) return `(${cond(depth + 1)} && ${cond(depth + 1)})`
      if (depth < 2 && c < 4) return `(${cond(depth + 1)} || ${cond(depth + 1)})`
      if (depth < 2 && c === 4) return `!(${cond(depth + 1)})`
      return c === 5 ? 'coin()' : `${place()} ${one(['==', '!=', '!='])} none`
    }
    const block = (depth: number, loop: boolean): string[] => Array.from({ length: 2 + pick(3) }, () => stmt(depth, loop)).flat()
    const stmt = (depth: number, loop: boolean): string[] => {
      const c = pick(depth > 2 ? 9 : 20)
      // (what is compared is used, with whatever is between)
      const known = one([place(), 's', 't.2'])
      if (c > 15) {
        const inside = [use(known), ...block(depth + 1, loop || c === 17), use(known)]
        if (c === 16) return [`if ${known} != none && ${cond(1)} {`, ...inside, '}', use(known)]
        if (c === 17) return [`while ${known} != none && tick() {`, ...inside, '}']
        if (c === 18) return [`if ${known} == none { ${known} = ${slice(known) ? 'full' : 'cell'} }`, use(known), `if ${known} == none {`, ...block(depth + 1, loop), `} elif ${cond(1)} {`, ...inside, '}']
        return [`if ${known} != none || ${cond(1)} {`, ...inside, `} else { ${known} = ${slice(known) ? 'full' : 'cell'} }`, `if ${known} != none { ${use(known)} }`]
      }
      if (c < 4) return [use(place())]
      if (c < 6) return [write(place())]
      if (c === 6) return [`return when coin() && ${cond()}`, `if ${known} != none { ${use(known)} }`]
      if (c === 7) return loop ? [`${one(['break', 'continue'])} when ${cond()}`] : [`assert coin() || coin() || coin() || ${cond()}`]
      if (c === 8) return nested > 0 ? [`inner${pick(nested)}()`] : [use(place())]
      if (c < 12) return [`if ${cond()} {`, ...block(depth + 1, loop), ...(pick(2) ? ['} else {', ...block(depth + 1, loop)] : []), '}']
      if (c === 12) return [`while ${cond()} && tick() {`, ...block(depth + 1, true), '}']
      if (c === 13) return ['loop {', 'break when !tick()', ...block(depth + 1, true), '}']
      if (c === 14) return ['do {', ...block(depth + 1, false), '}']
      return [`for _ in ${pick(3)} {`, ...block(depth + 1, true), '}']
    }
    const inner = Array.from({ length: pick(3) }, (_, k) => [`func inner${k}() {`, ...block(2, false), '}'])
    // (a nested function is declared before what follows it, not at the start)
    const body = [...block(0, false)]
    for (const f of inner) { body.push(...f); nested++; body.push(...block(0, false), ...block(1, false)) }
    return `export memory
global g: ?*u32 = none
global fuel: u32 = 40
global bits: u32 = 0
global nones: u32 = 0
global used: u32 = 0
data cell = 7:u32
data full = [1:u32, 2, 3]
data zeros = mut [0:u32; 2]
func empty() -> []u32 => (zeros as *[]u32).*
func use_slice(s: []u32) { used += 1  if s.ptr as u32 == 0 { nones += 1 } }
func use(p: *u32) { used += 1  if p as u32 == 0 { nones += 1 } }
func other(p: ?*u32) -> ?*u32 { g = p  return if coin() { cell } else { none } }
func coin() -> bool { bits = bits * 1103515245 + 12345  return bits >> 16 & 1 == 1 }
func tick() -> bool { fuel -= min(fuel, 1)  return fuel > 0 }
func body(p: ?*u32, q: ?*u32, s: ?[]u32) {
let t = (q, p, s)
${body.join('\n')}
}
export func run(seed: u32) -> u32 {
  (bits, fuel, nones) = (seed, 40, 0)
  body(if seed & 1 == 1 { cell } else { none }, if seed & 2 == 2 { cell } else { none }, if seed & 4 == 4 { full } else { none })
  return nones
}
export func uses() -> u32 => used
export func found() -> u32 => nones
`
  }

  const count = Number(process.env.NONE_PROGRAMS ?? 150)
  test('random programs', async () => {
    const first = Number(process.env.NONE_SEED ?? 1)
    const totals = { ran: 0, kept: 0, left: 0, used: 0 }
    for (let seed = first; seed < first + count; seed++) {
      const lines = program(seed).split('\n')
      const parsed = parse(lines.join('\n'))
      if (!parsed.module) throw new Error(`seed ${seed}: ${parsed.errors[0].message}\n${lines.join('\n')}`)
      // The uses the checker refuses are left out, and nothing else is refused
      const source = lines.join('\n')
      for (const e of typecheck(parsed.module, { source }).errors) {
        const line = source.slice(0, e.offset).split('\n').length - 1
        if (!/use(_slice)?\(/.test(lines[line]) || !/cannot assign \?(\*|\[\])u32 to (\*|\[\])u32: it may be none/.test(e.message)) throw new Error(`seed ${seed}: ${e.message} at ${lines[line]}\n${source}`)
        lines[line] = ''
        totals.left++
      }
      totals.kept += lines.filter((l) => /^use/.test(l)).length
      const { instance } = await WebAssembly.instantiate(await wasmOfSource(lines.join('\n')))
      const { run, uses, found } = instance.exports as { run: (seed: number) => number; uses: () => number; found: () => number }
      for (let input = 0; input < 64; input++) {
        try {
          if (run(input * 40503 + (input & 7)) !== 0) throw new Error(`seed ${seed}, input ${input}: a none was used\n${lines.join('\n')}`)
        } catch (e) {
          // (an assert that failed, maybe after a none was used)
          if (!(e instanceof WebAssembly.RuntimeError)) throw e
          if (found() !== 0) throw new Error(`seed ${seed}, input ${input}: a none was used\n${lines.join('\n')}`)
        }
      }
      totals.used += uses()
      totals.ran++
    }
    if (process.env.NONE_PROGRAMS) console.log(totals)
    expect(totals.kept).toBeGreaterThan(count)
    expect(totals.left).toBeGreaterThan(count)
    expect(totals.used).toBeGreaterThan(count * 50)
  }, 30_000 + count * 200)
})
