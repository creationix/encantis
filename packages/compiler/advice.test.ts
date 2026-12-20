// The code a message says to write has to be right: here programs with a
// mistake are generated, what the message writes out is put in, and the
// program has to compile and give what its author meant. A message that
// can't be sure says the rule alone (#650, #655).
import { describe, expect, spyOn, test } from 'bun:test'
import { typecheck } from './checker'
import { grammar } from './encantis-grammar'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

function messages(source: string): string[] {
  const parsed = parse(source)
  if (!parsed.module || parsed.errors.length) return parsed.errors.map((e) => e.shortMessage)
  return typecheck(parsed.module, { source }).errors.map((e) => e.message)
}

const EVERY = Number(process.env.EVERY ?? 7)
const LIMIT = 420_000 / EVERY

interface Pair { name: string; fixed: string; meant: string; helper?: string }

// Compiles each pair of functions, both of which take a u32 and give one, and
// compares what they give for some numbers: a trap is a result as well
async function same(prelude: string, pairs: Pair[]) {
  for (let at = 0; at < pairs.length; at += 60) {
    const some = pairs.slice(at, at + 60)
    const source = prelude + some.map(({ fixed, meant, helper = '' }, i) => `${helper}export func fixed${i}(x: u32) -> u32 ${fixed}\nexport func meant${i}(x: u32) -> u32 ${meant}\n`).join('')
    const errors = messages(source)
    if (errors.length) {
      // Which one it is
      for (const { name, fixed, meant, helper = '' } of some) {
        for (const code of [fixed, meant]) {
          const wrong = messages(`${prelude}${helper}func one(x: u32) -> u32 ${code}`)
          if (wrong.length) throw new Error(`${code}\n${wrong.join('\n')}\nfor ${name}`)
        }
      }
      throw new Error(errors.join('\n'))
    }
    const { instance } = (await WebAssembly.instantiate(await wasmOfSource(source) as BufferSource)) as unknown as WebAssembly.WebAssemblyInstantiatedSource
    const run = (name: string, x: number) => {
      try {
        return (instance.exports[name] as (x: number) => number)(x) >>> 0
      } catch (e) {
        return e instanceof WebAssembly.RuntimeError ? 'trap' : String(e)
      }
    }
    const values = (name: string) => [0, 1, 3, 4, 9, 10, 12, 258, 70000].map((x) => run(name, x))
    for (const [i, { name, fixed }] of some.entries()) expect({ name, fixed, values: values(`fixed${i}`) }).toEqual({ name, fixed, values: values(`meant${i}`) })
  }
}

describe('a second conversion', () => {
  const PRELUDE = `export memory
type P = (n: u16, xs: [3]u16)
type S = (out: u32, n: u32)
data p = P(300, [7, 259, 9])
data q = [300:u16, 2, 65535]
data words = [1:u32, 2]
func id(v: u16) -> u16 => v
func pick(s: []u8, v: u32) -> u32 => s.len * 1000 + v
func tick() { }
`
  // Each with its type
  const operands: [string, string][] = [
    ['y', 'u16'], ['(y)', 'u16'], ['(y + 1)', 'u16'], ['id(y)', 'u16'], ['y.id()', 'u16'], ['min(y, 300)', 'u16'], ['id((y - 1))', 'u16'],
    ['p.n', 'u16'], ['p.xs[1]', 'u16'], ['q[2]', 'u16'], ['(&q[1]).*', 'u16'], ['(1:u16, y).1', 'u16'], ['[y, 5][0]', 'u16'],
    ["'('", 'u16'], ['sizeof(P)', 'u32'], ['t.0.1', 'u16'], ['(n: y, m: 1:u16).n', 'u16'],
    ['if y == 3 { y } else { 260:u16 }', 'u16'], ['if y != 3 || y > 9 { y + 1 } elif y + 1 > 2 { 5 } else { y }', 'u16'], ['if let v = q[y] { v } else { y }', 'u16'],
    ['if y > 1 { if y > 4 { y } else { 1 } } else { y }', 'u16'],
  ]
  // Annotated, with the type
  const annotated: [string, string][] = [['y', 'u16'], ['(y)', 'u16'], ['300', 'u16'], ['-5', 'i32'], ['q[0]', 'u16'], ['5.0e+2', 'f64'], ['25.5', 'f64'], ['-1', 'i8']]
  const positions = [
    '=> «»', '{\n  return «»\n}', '{\n  tick()\n  return «»\n}', '{\n  let r: u32 = «»\n  return r\n}', '{\n  let r: u32 = 0\n  r = «»\n  r += 1\n  return r\n}',
    '{\n  assert «» > 2\n  return 1\n}', '{\n  tick()  assert «» > 2  return 1\n}', '{\n  return 1 when «» > 2\n  return 2\n}', '{\n  return «» when x > 2\n  return 2\n}',
    '=> pick("(", «»)', '=> (a: 1:u32, b: «»).b', '=> S(n: «», out: 2).n', '=> S(2, «»).n', '=> [1, «»][1]', '=> [«»; 2][1]', '=> ([«», 1], 3).0[0]',
    '=> 1 + «» * 2', '=> x - «»', '=> x *«»', '=> 7 ^ ~«»', '=> ((«» + 1) & 1023)', '=> words[x] ?? «»', '=> if «» > 2 { 5 } else { 6 }', '=> if x > 2 { «» } else { 6 }', '=> if x > 2 && «» < 9 { 1 } else { 6 }',
    '{\n  let r: u32 = 0\n  for k in «» & 7 { r += k }\n  return r\n}', '{\n  let r = words[0]\n  do { r += «» }\n  return r\n}',
  ]
  const spaces = [' ', '\n    ', ' /* ( */ ', ' // )\n  ']

  test('what is written out compiles, and is the conversion meant', async () => {
    const firsts: { text: string; helper: string; from: string; to: string }[] = []
    for (const [text, from] of operands) {
      for (const [op, to] of from === 'u32' ? [['as', 'u16']] : [['as', 'u8'], ['to', 'i32'], ['as', 'i16']]) firsts.push({ text: `${text}§${op} ${to}`, helper: text, from, to })
    }
    for (const [text, type] of annotated) firsts.push({ text: `${text}:${type}`, helper: text, from: type, to: type })
    const pairs: Pair[] = []
    let n = 0
    for (const first of firsts) {
      const op = first.text.split('§')[1]?.split(' ')[0]
      // One in seven, so that each operand meets many positions and
      // spacings, and three conversions now and then (EVERY=1 takes all)
      for (const at of positions) {
        n++
        if (n % EVERY !== 0) continue
        // (after a ( or a , y: may name a field, and gets no advice)
        if (first.text === 'y:u16' && /[(,] ?«/.test(at)) continue
        const space = spaces[n % spaces.length]
        const last = first.to === 'f64' ? 'to' : 'as'
        const third = n % 5 === 0 && first.to !== 'f64'
        // An annotation as the last, where it widens (#663)
        const to = n % 3 === 0 && (third || /^u/.test(first.to)) ? ':u32' : ` ${last} u32`
        const wrong = `${first.text.replace('§', space)}${space}${third ? `as u16${space}` : ''}${to.trim()}`
        const body = (code: string) => `{\n  let y0 = x & 0xffff\n  func body(y: u16, t: ((u16, u16), u32)) -> u32 ${at.replace('«»', () => code)}\n  return body(y0, ((2, y0), 3))\n}`
        const source = `${PRELUDE}func f(x: u32) -> u32 ${body(wrong)}`
        const said = messages(source)[0]
        expect({ source, said }).toEqual({ source, said: expect.stringContaining('a value takes one conversion: write the first in parentheses') })
        const write = said.split('in parentheses, ')[1]
        // Not where it is long, or has a block over several lines
        if (!write) {
          expect({ source, sure: !(wrong.includes('{') && wrong.includes('\n')) && wrong.replace(/\/\*.*?\*\//g, '').length < 70 }).toEqual({ source, sure: false })
          continue
        }
        const one = op ? `v ${op} ${first.to}` : 'v'
        const step = third ? `((${one}) as u16)${to}` : `(${one})${to}`
        const meant = `conv_${pairs.length}(${op || /[a-z]/.test(first.helper) ? first.helper : `${first.helper}:${first.from}`})`
        pairs.push({ name: source, fixed: body(write), meant: body(meant), helper: `func conv_${pairs.length}(v: ${first.from}) -> u32 => ${step}\n` })
      }
    }
    expect(pairs.length).toBeGreaterThan(200)
    await same(PRELUDE, pairs)
  }, LIMIT)

  test('the operand is read once, however long it is', () => {
    const counts = ['.a', '[0]', '(1)', ' as u8', '.*'].flatMap((part) => [40, 400].map((times) => {
      const match = spyOn(grammar, 'match')
      try {
        expect(messages(`func f(x: u32) -> u32 => x${part.repeat(times)} as u8 as u32`)[0]).toBe('a value takes one conversion: write the first in parentheses')
        return match.mock.calls.length
      } finally {
        match.mockRestore()
      }
    }))
    expect(Math.max(...counts)).toBeLessThanOrEqual(2)
  })
})

describe('a place that a comparison does not narrow', () => {
  const PRELUDE = `export memory
type R = (n: u32, s: i32)
data xs = mut [11:u32, 12, 13, 14, 15, 16, 17, 18, 19, 20]
data row = mut R(0, 0)
data ids = mut [0:u32, 0, 0, 0]
data sids = mut [0:i32, 0]
global gu: u32 = 0
global gi: i32 = 0
global gr: R = (0, 0)
func tick() { }
func tenth(i: u32#10) -> u32 => xs[i]
`
  const SETUP = `  let s = x as i32
  let t = (x as i32, 1)
  let k = x & 3
  let p = &row.n
  row = (x, x as i32)
  ids[..] = [x, x, x, x]
  sids[..] = [x as i32, x as i32]
  gu = x
  gi = x as i32
  gr = (x, x as i32)
`.replace('  row = (x, x as i32)\n', '  row.n = x\n  row.s = x as i32\n').replace('  ids[..] = [x, x, x, x]\n', '  for e in 4 { if let c = &ids[e] { c.* = x } }\n').replace('  sids[..] = [x as i32, x as i32]\n', '  sids[0] = x as i32\n  sids[1] = x as i32\n')
  // A place, whether it is in memory, and whether it is signed
  const places: [string, 'memory' | 'global' | 'local', boolean][] = [
    ['s', 'local', true], ['t.0', 'local', true], ['gu', 'global', false], ['gi', 'global', true], ['gr.n', 'global', false], ['gr.s', 'global', true],
    ['row.n', 'memory', false], ['row.s', 'memory', true], ['ids[1]', 'memory', false], ['ids[k]', 'memory', false], ['sids[1]', 'memory', true], ['p.*', 'memory', false],
  ]
  const comparisons = ['@ < 10', '10 > @', '!(@ >= 10)', '@ <= 9 && x < 9000', 'x < 9000 && @ < 10', '(@ < 10)']
  // Where the comparison is (its statement from # on), and the use is
  const forms: [string, boolean][] = [
    ['#assert C\nB\nreturn U', true], ['#if C {\nB\nreturn U\n}\nreturn 5', true], ['#return 5 when !(C)\nB\nreturn U', true], ['#let r = if C { U } else { 5 }\nB\nreturn r', true],
    ['tick()\n#if C { B\nreturn U } else { return 6 }', true], ['loop {\n#break when !(C)\nB\nreturn U\n}\nreturn 8', true],
    ['if x == 99 { return 1 } elif C {\nB\nreturn U\n}\nreturn 5', false], ['if x < 90 && (if C { true } else { false }) { }\nassert C\nB\nreturn U', false],
  ]
  const betweens = ['', 'let i = 1', 'let at = 2\nlet copy = 3', 'tick()', 'W', 'xs[3] = 7']

  test('the local compiles where it is written out, and gives what was meant', async () => {
    const pairs: Pair[] = []
    let n = 0
    for (const [place, where, signed] of places) {
      for (const comparison of comparisons) {
        for (const [form, has] of forms) {
          for (const between of betweens) {
            // (one in seven: each place meets each form and comparison)
            if (n++ % EVERY !== 0) continue
            const typed = pairs.length % 5 === 0 && signed
            const compared = (p: string, type: string) => comparison.replace('@', p).replace(/\b(10|9)\b/, typed ? `$1:${type}` : '$1')
            const body = (c: string, use: string, before = '') => `{\n${SETUP}${form.replaceAll('C', () => c).replace('B', () => between.replace('W', `${place} = ${place} + 1`)).replace('U', () => use).replace('#', () => before)}\n}`
            // (what is in memory and unsigned is proven to be an index, not
            // to be of a ranged type)
            const use = (p: string) => (where === 'memory' && !signed ? `tenth(${p})` : `xs[${p}]`)
            const source = body(compared(place, 'i32'), use(place))
            const said = messages(`${PRELUDE}func f(x: u32) -> u32 ${source}`)
            const hint = said.find((m) => m.includes("doesn't narrow")) ?? ''
            // Another value since, or maybe so: nothing is said of it. (What
            // comes after the use is written after it.)
            const useFirst = form.indexOf('U') < form.indexOf('B')
            const gone = !useFirst && (between === 'W' || (between.startsWith('xs') && where === 'memory'))
            expect({ source, said, hint: hint !== '' }).toEqual({ source, said, hint: !gone })
            const [, name, value] = /\(let (\w+) = (.*?)\), and compare/.exec(hint) ?? []
            const unsure = !has || (between === 'tick()' && where !== 'local' && !useFirst) || (comparison.startsWith('x') && place.includes('['))
            if (!gone) expect({ source, hint, written: name !== undefined }).toEqual({ source, hint, written: !unsure })
            if (!name) continue
            pairs.push({
              name: source,
              fixed: body(compared(name, 'u32'), use(name), `let ${name} = ${value}\n`),
              meant: body(compared(place, 'i32'), `(xs[${place}${signed ? ' as u32' : ''}] ?? 77)`),
            })
          }
        }
      }
    }
    expect(pairs.length).toBeGreaterThan(200)
    await same(PRELUDE, pairs)
  }, LIMIT)
})

describe('a constant too large for the i32 it gets (#658)', () => {
  const PRELUDE = `def all = 0xffffffff
func same(comptime T: type, a: T, b: T) -> T => a
func pair(comptime T: type, a: T, b: []T) -> T => a
func wide(v: i32) { }
`
  // A function with the constant, its use any type's, and whether a type is
  // sure: an i32 that is declared, or an operand, says the rule alone
  const places: [string, boolean][] = [
    ['let v = «»  use(v as u64)', true], ['let v = if c { «» } else { 3 }  use(v as u64)', true], ['let v = if c { «» } else { -3 }  use(v as u64)', true],
    ['let v = («», -1)  use(v.0 as u64)', true], ['let v = [«», 1]  use(v[0] as u64)', true], ['let v = [«», -1]  use(v[0] as u64)', true], ['let v = &[2, «»]  use(v[1] as u64)', true],
    ['let v = same(«», 1)  use(v as u64)', true], ['let v = same(-1, «»)  use(v as u64)', true], ['let v = «» >> n  use(v as u64)', true],
    ['use(«» as u64)', true], ['use((if c { «» } else { 1 }) as u64)', true], ['use(u as u64)  let u2 = «» to f64  use(u2 to u64)', true], ['let f = «» as f64  use(f to u64)', true],
    ['use((«» as u32) as u64)', true], ['let p = «» as *u8  use((p as u32) as u64)', true], ['for k in «» { use(k as u64)  break }', true],
    ['let v: i32 = «»', false], ['wide(«»)', false], ['let v = pair(«», ns)', false], ['let v = i + «»', false], ['let v = «» == 1', false], ['let v = [i, «»]', false],
    // Computed with: the type would be that of the other operands too
    ['let v = («» * 2) / 2  use(v as u64)', false], ['let v = -(«») + 1  use(v as u64)', false], ['let v = max(«», 1)  use(v as u64)', false], ['use((«» + -1) as u64)', false],
    ['let v = [«», -1][0]', false], ['let x = «» as u32#9', false],
  ]
  const program = (body: string) => `${PRELUDE}func use(v: u64) { }\nfunc f(c: bool, n: u32, i: i32, ns: []i32, u: u32) { ${body} }`

  test('each type written out is one its place takes', () => {
    let written = 0
    for (const constant of ['4294967295', '0xffffffff', 'all', '2147483648', '5000000000', '-2147483649', '-5000000000']) {
      for (const [place, sure] of places) {
        const source = program(place.replace('«»', () => constant))
        const said = messages(source)
        // (the cast to a float is an error of its own)
        expect({ source, said }).toEqual({ source, said: [expect.stringContaining("doesn't fit i32"), ...(place.includes('as f64') ? [expect.stringContaining("'as f64' on an i32")] : [])] })
        const write = /: write (?:the type it is used as, )?((?!a type on).*)/.exec(said[0])?.[1]
        if (!sure) expect({ source, write }).toEqual({ source, write: undefined })
        for (const code of write?.split(' or ') ?? []) {
          written++
          // In place of the cast, where the message writes it or drops it
          const cast = code.startsWith('(') || code.endsWith(', with no cast')
          const at = cast ? place.replace(/«» (as|to) (\*?\w+)/, '«»') : place
          const fixed = program(at.replace('«»', () => code.replace(', with no cast', '')))
          expect({ source, fixed, said: messages(fixed) }).toEqual({ source, fixed, said: [] })
        }
      }
    }
    expect(written).toBeGreaterThan(110)
  })

  test('a step back by a u32 takes the u32 that is named first', async () => {
    const step = (back: string) => `{\n  let dx = if x > 5 { ${back} } else { 0 }\n  return x + dx\n}`
    expect(messages(`def back = 0xffffffff\nfunc f(x: u32) -> u32 ${step('back')}`)[0]).toBe("4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64")
    await same('', [{ name: 'step', fixed: step('4294967295:u32'), meant: '=> if x > 5 { x - 1 } else { x }' }])
  })
})

// A C dereference and a Rust binding, written as Encantis writes them (#560)
describe('a * before a pointer and a & before a name', () => {
  const PRELUDE = `export memory
type Node = (next: *u32, n: u32)
data cell = mut [7:u32, 8]
func id(v: u32) -> u32 => v
func tick() { }
`
  // The operand, the stars before it and what was meant; and whether the
  // rewrite is certain
  const operands: [string, string, boolean][] = [
    ['*p', 'p.*', true], ['*q.next', 'q.next.*', true], ['**pp', 'pp.*.*', true],
    ['*ps[0]', 'ps[0].*', false], ['*xs[i]', '(if let e = xs[i] { e.* } else { 0 })', false], ['*ps\n    [0]', 'ps[0].*', false], ['*ps // )\n    [0]', 'ps[0].*', false], ['*q\n    .next', 'q.next.*', false],
  ]
  const positions = ['=> 1 + «»', '=> id(«»)', '{\n  let r = «»\n  return r\n}', '{\n  let r = «»\n  tick()\n  return r\n}', '{\n  return «»\n}', '=> if «» > 2 { 1 } else { 0 }', '=> [«», 1][0]']
  const body = (code: string) => `{\n  func g(p: *u32, pp: **u32, ps: *[1]*u32, xs: []*u32, q: *Node, i: u32) -> u32 ${code}\n  let n: *Node = &(next: &5, n: 9)\n  return g(&cell[0], n as **u32, &[&3], &[&3, &4], n, x)\n}`

  test('a rewrite compiles and reads what the pointer points to', async () => {
    const pairs: Pair[] = []
    for (const [operand, meant, sure] of operands) {
      for (const at of positions) {
        const source = `${PRELUDE}func f(x: u32) -> u32 ${body(at.replace('«»', () => operand))}`
        const said = messages(source)
        const write = /write '([a-z].*)'$/.exec(said[0])?.[1]
        // (in an array a * starts a type)
        if (!said[0].includes('dereference') && at.includes('[«»')) continue
        expect({ source, said, sure: write !== undefined }).toEqual({ source, said: [expect.stringContaining('no dereference')], sure })
        if (write) pairs.push({ name: source, fixed: body(at.replace('«»', () => write)), meant: body(at.replace('«»', () => meant)) })
      }
    }
    expect(pairs.length).toBeGreaterThan(15)
    await same(PRELUDE, pairs)
  })

  test('a binding compiles with the & removed, wherever its value is one to bind', () => {
    for (const name of ['a', 'data', 'mut', '_', '_a']) {
      for (const [value, plain] of [['p', true], ['&xs[i]', true], ['ps[i]', false], ['&x', false], ['&q.n', true], ['&v.n', false]] as const) {
        for (const form of ['let @ = «»\n  tick()', 'if let @ = «» { tick() }', 'if x == 1 { } elif let @ = «» { tick() }']) {
          const program = (name: string, use = 'tick()') => `${PRELUDE}func f(p: *u32, ps: []*u32, xs: []u32, q: *Node, v: Node, i: u32, x: u32) {\n  ${form.replace('@', name).replace('«»', value).replace('{ tick() }', `{ ${use} }`)}\n}`
          const [said] = messages(program(`&${name}`))
          expect(said).toStartWith('a binding takes no &')
          expect(said.includes('is a keyword')).toBe(name === 'data' || name === 'mut')
          const reads = /then '(.*)' reads/.exec(said)?.[1]
          if (plain && /^(a|_)$/.test(name)) expect({ form, value, said: messages(program(name, reads && `let r = ${reads}`)) }).toEqual({ form, value, said: [] })
        }
      }
    }
  })
})

describe('a constant that is no value of a type parameter (#570)', () => {
  const uses = ['let s: T = «»', 'let s = x + «»', 'let s = min(x, «»)', 'let s = x  s += «»', 'let s = if c { x } else { «» }', 'let s = x * («»)', 'let s = id(T, «»)']
  const program = (type: string, use: string) => `def three = 3\nfunc id(comptime T: type, v: T) -> T => v\nfunc f(comptime T: ${type}, x: T, c: bool) -> T {\n  ${use}\n  return s\n}\nfunc g(a: f32, b: f64) -> f64 => f(a, true) + f(b, true)`

  test('an integer at a float is written as the float it is', () => {
    for (const use of uses) {
      for (const [constant, float] of [['0', '0.0'], ['1', '1.0'], ['-7', '-7.0'], ['0x10', '16.0'], ['three', '3.0'], ['300', '300.0']]) {
        const source = program('float', use.replace('«»', constant))
        const said = messages(source)
        expect({ source, said }).toEqual({ source, said: [expect.stringMatching(/integer literal at the type parameter T: write -?[\d.]+$/)] })
        const write = said[0].split('write ')[1]
        const fixed = program('float', use.replace('«»', write))
        expect({ source, write, said: messages(fixed) }).toEqual({ source, write: float, said: [] })
      }
    }
  })

  // What the program does is what it does with each literal a float: the value
  // of an expression in its place leaves out what else it does
  test('an expression is not written out, and its literals as floats do what it does', async () => {
    const prelude = 'global calls: u32 = 0\nfunc hit(v: bool) -> bool { calls += 1  return v }\n'
    const body = (type: string, code: string) => `{\n  calls = 0\n  let r = ${type === 'T' ? 'g(f64, x)' : 'g(x)'}\n  return (r to u32) * 10 + calls\n}`
    const pairs: Pair[] = []
    for (const [n, code] of ['if hit(x > 3) { 1 } else { 1 }', 'if hit(x > 3) { 1 } else { 2 }', '(if hit(x > 3) { 7 } else { 9 }) / 2', '7 / 2', '1 + 2 * 3', '(if hit(x > 3) { 7 } elif hit(x > 1) { 8 } else { 9 })', '7 % 4', '1 << 3'].entries()) {
      for (const type of ['T', 'f64']) {
        const helper = (code: string, name = 'g') => type === 'T' ? `func ${name}(comptime T: float, x: u32) -> T => ${code}\n` : `func ${name}(x: u32) -> f64 => ${code}\n`
        const said = messages(`${prelude}${helper(code)}`)
        const integers = /%|<</.exec(code)?.[0]
        expect({ code, type, said }).toEqual({ code, type, said: [`integer literal at ${type === 'T' ? 'the type parameter T' : 'f64'}: ${integers ? `floats have no '${integers}', so write the value as a float` : `write the literals it is made of as floats${code.includes('/') ? ", whose '/' keeps the fraction" : ''}`}`] })
        // Told so, the floats in the branches: the calls are still made
        const floats = integers ? (code === '7 % 4' ? '3.0' : '8.0') : code.replace(/(?<![\w> ]|x > )\d|(?<=\{ |\/ |\+ |\* )\d/g, '$&.0')
        const calls = code.includes('elif') ? 'if x > 3 { 1 } else { 2 }' : code.includes('hit') ? '1' : '0'
        const value = code.includes('elif') ? 'if x > 3 { 7.0 } elif x > 1 { 8.0 } else { 9.0 }' : floats.replaceAll('hit(x > 3)', 'x > 3')
        const name = `g${n}_${type.toLowerCase()}`
        pairs.push({ name: code, helper: helper(floats, name), fixed: body(type, code).replace('g(', `${name}(`), meant: `=> ((${value}) to u32) * 10 + (${calls})` })
      }
    }
    await same(prelude, pairs)
  })

  test('a constant beside a float is written out only where it is a literal', () => {
    const said = (code: string) => messages(`func hit() -> bool => true\nfunc f() -> f64 => ${code}`)
    for (const [code, write] of [
      ['1.5 + 1', 'write 1.0'], ['1.5 + (1)', 'write 1.0'], ['if hit() { 1 } else { 1.5 }', 'write 1.0'],
      ['(if hit() { 1 } else { 1 }) + 1.5', 'write the literals it is made of as floats'], ['7 / 2 + 1.5', "write the literals it is made of as floats, whose '/' keeps the fraction"],
      ['7 % 4 + 1.5', "floats have no '%', so write the value as a float"],
    ]) expect({ code, said: said(code) }).toEqual({ code, said: [`integer and float literals do not mix: ${write}`] })
  })

  test('a literal no type of the class holds gets the rule', () => {
    for (const code of ['1 << 128', '340282366920938463463374607431768211456']) {
      expect(messages(`func f(comptime T: float) -> T => ${code}`)).toEqual(['340282366920938463463374607431768211456 is not a value of every type T: float may be, such as f32'])
      expect(messages(`func f() -> f32 => ${code}`)).toEqual(['integer literal at f32: the type holds no number that large'])
      expect(messages(`func f() -> f64 => ${code}`)).not.toEqual([])
    }
  })

  test('a float is shown as it is written, with a class that it is a value of', () => {
    for (const use of uses.slice(0, 1)) {
      for (const [constant, sure] of [['0.0', true], ['0.50', true], ['-2.5', true], ['1.0e2', true], ['1.0e300', false]] as const) {
        const source = program('ord', use.replace('«»', constant))
        const [said] = messages(source)
        expect(said).toBe(`${constant} is not a value of the type parameter T: ord, which may be no number${sure ? ': declare comptime T: float' : ''}`)
        expect(messages(program('float', use.replace('«»', constant))).length === 0).toBe(sure)
      }
    }
  })
})

// A message is in place of another, never of an error: which programs are
// refused was pinned before their messages changed (#667)
describe('what is refused does not depend on what is said', () => {
  const codes = [
    '0', '1.5', '4294967295', '(1 << 31)', '7 / 2', '1 << 128', 'if c { 1 } else { 4294967295 }', '4294967295 as f32', '(1 << 31) as f32', '(1 << 31) as u64', '(1 << 31) to f32', '4294967295 to f32', '4294967295 as T', '4294967295 as u32#n',
    '(1 << 31) as u32#n', '4294967295 as *[n]u8', '4294967295 within u32', '(0 - 4294967295) as bool', '(1 << 31) asbits f32', '4294967295 as Missing', '(1 << 31) as Missing', 'h(1, 2)', 'h(x)', 'h(n)', 'max(x, 1 << 31)', 'x + 0', 'x + 7 / 2',
    '{ let d = n % 6  d = n  return xs[d] }', '{ let d = x  d = x  return d }', '{ let v = (1 << 31) as f32  return 0 }',
  ]
  // A digit for each code: 1 where it is refused, of a generic that nothing
  // instantiates. What is refused for every number is (generic-numbers.test.ts),
  // so a generic with a number refuses what the function without one does
  const pinned: [string, string][] = [
    ['comptime n: u32, x: u32 -> f32', '101111111111111111111111111111'],
    // (d is n there, and some n is an index of xs)
    ['comptime n: u32, x: u32 -> u32', '010001011111111111111111000001'],
    ['comptime n: u32, x: u32 -> u64', '010001011111111111111111000001'],
    ['comptime T: float, comptime n: u32, x: T -> T', '101111111111111111111111111101'],
    ['comptime T: int, comptime n: u32, x: T -> T', '011101111111111111111111100101'],
    ['comptime T: type, comptime n: u32, x: T -> T', '111111111111111111111111111101'],
    ['comptime T: float, x: T, n: u32 -> T', '101111111111111111111111111101'],
    ['comptime T: ord, x: T, n: u32 -> T', '111111111111111111111111111101'],
    ['x: u32, n: u32 -> f32', '101111111111111111111111111111'],
    ['x: u32, n: u32 -> u64', '010001011111111111111111000101'],
  ]
  const program = (signature: string, code: string) => `func h(a: u32) -> u32 => a\nfunc h(a: u64) -> u32 => 1\n`.repeat(code.startsWith('h(') ? 1 : 0) + `func f(${signature.replace(' ->', ', c: bool, xs: *[6]u32) ->')} ${code.startsWith('{') ? code : `=> ${code}`}`

  test('each program is refused that was, and no other', () => {
    for (const [signature, refused] of pinned) {
      const found = codes.map((code) => (messages(program(signature, code)).length > 0 ? '1' : '0')).join('')
      expect({ signature, found }).toEqual({ signature, found: refused })
    }
  })

  test('a constant too large in a cast that is refused too, in a generic with a number', () => {
    expect(messages('func f(comptime n: u32) -> f32 => (1 << 31) as f32')).toEqual(['cannot assign int(2147483648) to i32: write a type', "'as f32' on an i32 changes the kind of number: write 'to' instead of 'as'"])
  })
})
