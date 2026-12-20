// A range of a slice costs what the loop written by hand does (#584): whether
// it fits is whether it is there, an empty one's address is chosen only where
// something can see it, and a loop walks a range from its start to its end.

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, watOfSource } from './test-utils'

const run = async (source: string) =>
  (await WebAssembly.instantiate(new WebAssembly.Module((await wasmOfSource(source)) as BufferSource), {})).exports as Record<string, (...args: number[]) => number>

function body(source: string, name: string): string {
  const wat = watOfSource(source)
  const start = wat.indexOf(`(func $${name} `)
  const end = wat.indexOf('\n  (func ', start + 1)
  return wat.slice(start, end < 0 ? undefined : end)
}

// The sizes of a module's functions, as its code section gives them
const codeSizes = (wasm: Uint8Array) => {
  let at = 8
  const number = () => {
    let n = 0
    for (let shift = 0; ; shift += 7) {
      const byte = wasm[at++]
      n |= (byte & 127) << shift
      if (byte < 128) return n
    }
  }
  // (a size is read first: reading it moves `at`)
  const skip = () => {
    const size = number()
    at += size
    return size
  }
  while (wasm[at++] !== 10) skip()
  number()
  return Array.from({ length: number() }, skip)
}

describe('a range that is tested where it is read', () => {
  const SEEN = `export memory
type Cell = (x: u32, y: u32)
func place(r: []Cell) -> (u32, u32) => (r.ptr as u32, r.len)
export func either(p: u32, n: u32, a: u32, b: u32) -> (u32, u32) {
  let s: []Cell = (p as [*]Cell, n)
  return place(s[a..b] ?? (64 as [*]Cell, 77:u32))
}
export func bound(p: u32, n: u32, a: u32, b: u32) -> (u32, u32) {
  let s: []Cell = (p as [*]Cell, n)
  if let r = s[a..b] { return place(r) }
  return (64, 77)
}
export func held(p: u32, n: u32, a: u32, b: u32) -> (u32, u32) {
  let s: []Cell = (p as [*]Cell, n)
  let o: ?[]Cell = s[a..b]
  return place(o ?? (64 as [*]Cell, 77:u32))
}
export func there(p: u32, n: u32, a: u32, b: u32) -> (u32, u32) {
  let s: []Cell = (p as [*]Cell, n)
  let some = if s[a..b] != none { 1:u32 } else { 0 }
  return (some, if s[a..b] == none { 1 } else { 0 })
}
export func count(p: u32, n: u32, a: u32, b: u32) -> (u32, u32) {
  let s: []Cell = (p as [*]Cell, n)
  let r = s[a..b] ?? (64 as [*]Cell, 77:u32)
  return ((s[a..b] ?? (64 as [*]Cell, 77:u32)).len, r.len)
}`

  test('is none only where it does not fit, at every address a slice can have', async () => {
    const e = (await run(SEEN)) as unknown as Record<string, (...args: number[]) => [number, number]>
    const get = (name: string, ...args: number[]) => e[name](...args).map((x) => x >>> 0)
    const end = 2 ** 32
    // (0, 0), the start of memory, the middle, and up to its last byte
    for (const [p, n] of [[0, 0], [8, 0], [8, 3], [4096, 2], [end - 8, 1], [end - 24, 3], [end - 24, 2]]) {
      for (const [a, b] of [0, 1, 2, 3, 4, end - 1].flatMap((x) => [0, 1, 2, 3, 4, end - 1].map((y) => [x, y]))) {
        const fits = a <= b && b <= n
        const at = (p + a * 8) % end
        const want = !fits ? [64, 77] : [at !== 0 ? at : a === 0 ? 8 : end - 1, b - a]
        const said = [p, n, a, b]
        for (const name of ['either', 'bound', 'held']) expect([name, ...said, ...get(name, ...said)]).toEqual([name, ...said, ...want])
        expect([...said, ...get('there', ...said)]).toEqual([...said, fits ? 1 : 0, fits ? 0 : 1])
        expect([...said, ...get('count', ...said)]).toEqual([...said, want[1], want[1]])
      }
    }
  })

  test('chooses no address where none is seen, and one where it is', () => {
    const f = (code: string) => body(`func keep(x: []u32) { }\nfunc f(xs: []u32, a: u32, b: u32) -> u32 {\n${code}\nreturn 0\n}`, 'f')
    for (const code of [
      'for x in xs[a..b] ?? [] { a += x }', 'for i, x in xs[1..] ?? xs { a += x * i }', 'if let r = xs[a..] { for x in r { b += x } }',
      'if let r = xs[a..b] { return r.len + (r[0] ?? 1) }', 'let r = xs[a..b] ?? []\nfor x in r { a += x }\nreturn r.len', 'return if xs[a..b] == none { 1 } else { 0 }',
    ]) expect([code, /select \(i32\.const -1\)|i32\.const 8\)/.test(f(code))]).toEqual([code, false])
    for (const code of ['keep(xs[a..b] ?? xs)', 'if let r = xs[a..b] { keep(r) }', 'if let r = xs[a..b] { return r.ptr as u32 }', 'let r = xs[a..b] ?? xs\nif r == xs { return 1 }', 'if let r = xs[a..b] { r = xs }']) {
      expect([code, f(code).includes('(select (select (i32.const -1) (i32.const 8)')]).toEqual([code, true])
    }
  })

  test('a loop over one goes from its start to its end, with one test', () => {
    const f = body('func f(xs: []u32, x: u32, from: u32) -> i32 {\nif let rest = xs[from..] {\nfor i, y in rest { return (from + i) as i32 when y == x }\n}\nreturn -1\n}', 'f')
    expect(f).toContain('(if $break (i32.lt_u (local.get $from) (local.get $xs_len))')
    expect(f.match(/\(if /g)?.length).toBe(2)
    expect(f).not.toContain('$rest_ptr (')
    // With an else, which an empty range does not take, there are two
    const both = body('func f(xs: []u32, from: u32) -> u32 {\nlet t: u32 = 0\nif let rest = xs[from..] {\nfor y in rest { t += y }\n} else { t = 9 }\nreturn t\n}', 'f')
    expect(both).toContain('(i32.le_u (local.get $from) (local.get $xs_len))')
    expect(both).toContain('(if $break (i32.ne (local.get $from) (local.get $xs_len))')
  })

  test('a loop over a variable given one is the loop over the range', () => {
    const f = (code: string) => body(`func f(s: []u32, a: u32, b: u32) -> u32 {\nlet t: u32 = 0\n${code}\nreturn t\n}`, 'f')
    const loop = /\(if \$break \(i32\.and \(i32\.lt_u \(local\.get \S+\) \(local\.get \S+\)\) \(i32\.le_u \(local\.get \S+\) \(local\.get \S+\)\)\)/g
    expect(f('for x in s[a..b] ?? [] { t += x }').match(loop)?.length).toBe(1)
    expect(f('let r = s[a..b] ?? []\nfor x in r { t += x }').match(loop)?.length).toBe(1)
    expect(f('let r = s[a..b] ?? []\na = 9\nfor i, x in r { t += x * i }').match(loop)?.length).toBe(1)
    expect(f('let r = s[a..b] ?? s\nfor x in r { t += x }').match(loop)).toBe(null)
  })

  test('a variable given one keeps the bounds and the length it was tested with', async () => {
    const loops = (write: string) => `export func f(a: u32, b: u32) -> u32 {
  let s: []u8 = "abcdefgh"
  let t: u32 = 0
  let r = s[a..b] ?? []
  ${write}
  for i, x in r { t = t * 10 + x - 'a' + i }
  return t
}`
    for (const write of ['', 's.len = 0', 's = "zz"', 's.len = 100', 'a = 0', 'b = 0', 'a = b']) {
      const e = await run(loops(write))
      expect([write, e.f(1, 4), e.f(0, 8) >>> 0, e.f(2, 9), e.f(4, 1), e.f(3, 3)]).toEqual([write, 135, 2469134, 0, 0, 0])
    }
  })

  // What is no variable's name is no use of the variable, and every use is
  // seen: an empty range starts where its elements would only where nothing
  // reads where it starts.
  test('a variable is used where it is named, and not where a field, an argument, a label or a literal is', () => {
    const f = (code: string) => body(`type Box = (r: u32, k: u32)\nfunc keep(x: []u8) { }\nfunc box(b: Box) -> u32 => b.k\nfunc f(s: []u8, a: u32, b: u32, v: Box) -> u32 {\nlet t: u32 = 0\nlet q: []u8 = s\nif let r = s[a..b] {\nfor x in r { t += x }\n${code}\n}\nreturn t\n}`, 'f')
    const chosen = (code: string) => /\(select \(i32\.const -1\) \(i32\.const 8\)/.test(f(code))
    for (const code of ['', 't += v.r', 't += box(Box(r: 1, k: 2))', 'loop r { break r }', 'do r { break r when t == 1 }', 'keep("r")', 'v.r = 2', 't += r.len', 't += r[0] ?? 1', 'let (r: y, k: z) = v\nt += y + z', 'let y = 0:u32\n(r: y, k: t) = v\nt += y']) {
      expect([code, chosen(code)]).toEqual([code, false])
    }
    for (const code of ['keep(r)', 'r.keep()', 'let y = (r:, k: 1)\nkeep(y.r)', 'let y = (r, 1)\nkeep(y.0)', 't += r.ptr as u32', 'r = s', '(r, _) = (s, 1)', 'r.len = 2', 'r.len += 1', 'defer keep(r)', 'func g() { keep(r) }\ng()', 'if r == s { t = 1 }',
      'q = if t == 1 { s } else { r }', 'keep(r[0..] ?? "")', 'keep((r))']) {
      expect([code, chosen(code)]).toEqual([code, true])
    }
  })

  test('a length stated of an empty one is of the elements where a function\'s result has them', async () => {
    const e = await run(`global null: u32 = 0
func cut(s: []u32, a: u32, b: u32) -> []u32 => s[a..b] ?? []
func lay() {
  let at = null as [*]mut u32
  at[1] = 9
  at[3] = 5
}
export func here(a: u32) -> u32 {
  lay()
  let s: []u32 = (null as [*]u32, 0:u32)
  let r = s[a..0] ?? []
  r.len = 2
  return r[1] ?? 77
}
export func twin(a: u32) -> u32 {
  lay()
  let s: []u32 = (null as [*]u32, 0:u32)
  let r = cut(s, a, 0)
  r.len = 2
  return r[1] ?? 77
}`)
    expect([e.here(0), e.twin(0)]).toEqual([5, 5])
  })

  // Each operand is written once: one inside another inside another would
  // else double at each
  test('nested comparisons, fallbacks and branches are written once', () => {
    const nested = (depth: number, around: (inner: string, at: number) => string) => {
      let inner = 'a'
      for (let i = 0; i < depth; i++) inner = around(inner, i)
      const wat = body(`func f(s: []u8, a: u32, b: u32, c: u32) -> u32 {\nreturn ${inner}\n}`, 'f')
      return wat.match(/\(local\.get \$b\)/g)!.length
    }
    for (const around of [
      (x: string) => `(if s[${x}..b] == none { 1:u32 } else { 2:u32 })`,
      (x: string) => `(if none != s[${x}..b] { 1:u32 } else { 2:u32 })`,
      (x: string) => `(if (s[${x}..b] ?? "") == none { 1:u32 } else { 2:u32 })`,
      (x: string) => `(s[${x}..b] ?? "").len`,
      (x: string, i: number) => `(if let r${i} = s[${x}..b] { r${i}.len } else { 2:u32 })`,
      (x: string, i: number) => `(if let r${i} = s[c..b] { ${x} } else { 2:u32 })`,
    ]) {
      const [two, twelve] = [nested(2, around), nested(12, around)]
      expect([around('x', 0), twelve]).toEqual([around('x', 0), two * 6])
    }
  })

  test('a loop reads the bounds as they were, whatever its body or a branch assigns', async () => {
    const e = await run(`data xs = [1:u32, 2, 3, 4, 5, 6, 7, 8]
export func body(a: u32, b: u32) -> u32 {
  let s: []u32 = xs
  let t: u32 = 0
  for i, x in s[a..b] ?? [] {
    a = 7
    b += 1
    s = s[..1] ?? s
    t = t * 10 + x + (a + i) * 100000
  }
  return t
}
export func branch(a: u32, b: u32) -> u32 {
  let s: []u32 = xs
  let t: u32 = 0
  if let r = s[a..b] {
    a = 0
    for x in r { t = t * 10 + x }
    s = s[..0] ?? s
    for i, x in r { t = t * 10 + x + i }
    b = 1
  }
  return t * 10 + b
}
export func nested(a: u32, b: u32) -> u32 {
  let s: []u32 = xs
  let t: u32 = 0
  if let r = s[a..b] {
    func all() { for x in r { t = t * 10 + x } }
    func move() { a = 0 }
    move()
    for x in r { t = t * 10 + x }
    all()
  }
  return t
}
export func again(a: u32, b: u32) -> u32 {
  let t: u32 = 0
  for k in 3 {
    let r = (xs as [*]u32)[a + k..b]
    a += 1
    for x in r { t = t * 10 + x }
    b -= 1
    for i, x in r { t += (x - i) * 1000000 }
  }
  return t
}`)
    expect(e.body(1, 4)).toBe([2, 3, 4].reduce((t, x, i) => t * 10 + x + (7 + i) * 100000, 0))
    expect(e.branch(1, 4)).toBe(([2, 3, 4].reduce((t, x, i) => t * 10 + x + i, 234)) * 10 + 1)
    expect(e.branch(3, 3)).toBe(1)
    expect(e.branch(5, 4)).toBe(4)
    expect(e.nested(1, 3)).toBe(2323)
    // r is xs[0..6], xs[2..5], xs[4..4]
    expect(e.again(0, 6) >>> 0).toBe(((123456 + 6 * 1000000) * 1000 + 345 + 9 * 1000000) % 2 ** 32)
  })
})

// A range that is proven needs no fallback: one that is written costs nothing,
// and an `if let` of it no more than that of a range that is tested (#693).
describe('a proven range is as small with a fallback or an if let', () => {
  const FACTS = [['assert s.len >= 4', '4..'], ['assert s.len >= 4', '1..4'], ['let n = s.len\nassert a <= n', 'a..'], ['assert a <= s.len', '..a'], ['assert a <= b && b <= s.len', 'a..b'], ['assert a + 1 <= s.len', 'a + 1..']]
  // A function for each body, f0, f1, ..., after the same fact
  const source = (fact: string, ...bodies: string[]) => `func keep(x: []u8) -> u32 => x.len * 1000 + (x.ptr as u32)
${bodies.map((body, i) => `export func f${i}(s: []u8, a: u32, b: u32) -> u32 {\nlet z = 0:u32\n${fact}\n${body}\n}`).join('\n')}`
  // The bytes of each body, without those of what comes before it
  const bytes = async (fact: string, bodies: string[]) => {
    // (after each function is the one its export calls it through)
    const all = codeSizes(await wasmOfSource(source(fact, 'return 0', ...bodies))).slice(-2 * (bodies.length + 1))
    const [none, ...sizes] = all.filter((_, i) => i % 2 === 0)
    return sizes.map((size) => size - none)
  }

  test('and is the same slice, however it is used', async () => {
    const cells = Array.from({ length: 12 }, (_, i) => i * 3 + 1)
    const at = 256
    const BOUNDS: Record<string, (n: number, a: number, b: number) => [number, number]> = {
      '4..': (n) => [4, n], '1..4': () => [1, 4], 'a..': (n, a) => [a, n], '..a': (_, a) => [0, a], 'a..b': (_, a, b) => [a, b], 'a + 1..': (n, a) => [a + 1, n],
      'a + b..': (n, a, b) => [a + b, n], '..a + b': (_, a, b) => [0, a + b], 'a..b + 1': (_, a, b) => [a, b + 1],
    }
    const facts = [...FACTS, ['assert a + b <= s.len', 'a + b..'], ['assert a + b <= s.len', '..a + b'], ['assert a <= b + 1 && b + 1 <= s.len', 'a..b + 1']]
    const loop = (xs: number[]) => xs.reduce((z, x, i) => z + i * x, 0)
    const uses: [string, (xs: number[], start: number) => number][] = [
      ['for i, x in R ?? [] { z += i * x }\nreturn z', loop],
      ['for i in R ?? "" { return i }\nreturn 0', (xs) => xs[0] ?? 0],
      ['return (R ?? []).len', (xs) => xs.length],
      ['return keep(R ?? [])', (xs, start) => xs.length * 1000 + start],
      ['let r = R ?? []\nfor i, x in r { z += i * x }\nreturn z', loop],
      ['return if let t = R { t.len } else { 99 }', (xs) => xs.length],
      ['return if let t = R { keep(t) } else { 99 }', (xs, start) => xs.length * 1000 + start],
      ['if let t = R { for i, x in t { z += i * x } } else { z = 99 }\nreturn z', loop],
      ['if let t = R { s = ""\nfor i, x in t { z += i * x } }\nreturn z', loop],
      ['return if a > 99 { 98 } elif let t = R { t.len } else { 99 }', (xs) => xs.length],
      ['return if let _ = R { 1 } else { 0 }', () => 1],
      ['return if R == none { 1 } else { 0 }', () => 0],
    ]
    for (const [fact, range] of facts) {
      const e = await run(`export memory\n${source(fact, ...uses.map(([use]) => use.replace('R', `s[${range}]`)))}`)
      new Uint8Array((e as unknown as { memory: WebAssembly.Memory }).memory.buffer).set(cells, at)
      for (const [i, [use, value]] of uses.entries()) for (const n of [4, 5, 12]) for (const a of [0, 1, 3, 4]) for (const b of [0, 1, 3]) {
        const [start, end] = BOUNDS[range](n, a, b)
        if (start > end || end > n) continue
        expect({ fact, range, use, n, a, b, gives: e[`f${i}`](at, n, a, b) >>> 0 }).toEqual({ fact, range, use, n, a, b, gives: value(cells.slice(start, end), at + start) })
      }
    }
  })

  test('?? [] and ?? "" give the bytes of the range alone', async () => {
    const uses = ['for i in R { return i }\nreturn 0', 'for i in R { z += i }\nreturn z', 'for i, x in R { z += i * x }\nreturn z', 'return (R).len', 'return (R)[0] ?? 7', 'return keep(R)', 'let r = R\nfor i in r { z += i }\nreturn z', 'let r = R\nreturn r.len', 'let r = R\nreturn keep(r)']
    for (const [fact, range] of FACTS) {
      const whole = (value: string) => wasmOfSource(source(fact, ...uses.map((use) => use.replace('R', value))))
      const alone = await whole(`s[${range}]`)
      for (const none of ['[]', '""', '(s[..0] ?? [])']) {
        const written = await whole(`s[${range}] ?? ${none}`)
        expect({ range, none, same: Buffer.from(written).equals(Buffer.from(alone)) }).toEqual({ range, none, same: true })
      }
    }
  })

  test('an if let, a _ and a comparison with none are no larger than where it is tested', async () => {
    const uses = ['return if let t = R { t.len } else { 0 }', 'if let t = R { for i in t { return i } }\nreturn 0', 'if let t = R { for i, x in t { z += i * x } } else { z = 9 }\nreturn z', 'if let t = R { s = ""\nfor i in t { z += i } }\nreturn z', 'return if let t = R { keep(t) } else { 0 }', 'return if let _ = R { 1 } else { 0 }', 'return if R == none { 1 } else { 0 }']
    for (const [fact, range] of FACTS) {
      const bodies = uses.map((use) => use.replace('R', `s[${range}]`))
      const [proven, tested] = [await bytes(fact, bodies), await bytes('', bodies)]
      expect({ range, larger: bodies.filter((_, i) => proven[i] > tested[i]), count: proven.length }).toEqual({ range, larger: [], count: uses.length })
    }
  })
})

// Programs of random loops over ranges, each with a twin whose ranges come
// from a function, so that nothing is known of them where they are used: they
// do the same, of none, empty and full ranges.
describe('a range used where it is made is the range that a function gives', () => {
  const rng = (seed: number) => {
    let s = seed
    return () => {
      s = (s + 0x6d2b79f5) | 0
      let t = Math.imul(s ^ (s >>> 15), 1 | s)
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296
    }
  }

  function program(seed: number): { plain: string; twin: string; ranges: number } {
    const random = rng(seed)
    const below = (n: number) => Math.floor(random() * n)
    const pick = <T>(xs: readonly T[]): T => xs[below(xs.length)]
    let names = 0
    let ranges = 0
    const VARS = ['a', 'b', 'c', 'cell.at']
    // A range as written, and as the twin has it, marked apart in the text
    const site = (plain: string, twin: string) => {
      ranges++
      return `«${plain}¦${twin}»`
    }
    const bound = () => (random() < 0.75 ? pick(VARS) : random() < 0.6 ? String(below(4)) : pick(['a + 1', 'b - 1', 'n', 's.len', '(w as u32)']))
    const object = () => pick(['s', 's', 's', 'cell.xs', 'grid'])
    // One that may be none. Not a whole slice, s[0..]: it is s itself, also
    // where s is at address 0, and a function gives an empty one at 8 there.
    const tested = () => {
      const [o, from, to] = [object(), bound(), bound()]
      const form = below(5)
      const x = from === '0' && (form === 0 || to === 's.len') ? 'a' : from
      const y = to === 's.len' && form === 1 ? 'b' : to
      return form === 0 ? site(`${o}[${x}..]`, `cut(${o}, ${x}, ${o}.len)`)
        : form === 1 ? site(`${o}[..${y}]`, `cut(${o}, 0, ${y})`)
        : site(`${o}[${x}..${y}]`, `cut(${o}, ${x}, ${y})`)
    }
    // One held as an optional
    const held = () => {
      const [o, x, y] = [object(), pick(VARS), bound()]
      return site(`${o}[${x}..${y}]`, `cut(${o}, ${x}, ${y})`)
    }
    const fallback = () => pick(['[]', '[]', 's', 'spare', 'whole'])
    // One that is always there
    const there = (): string => pick([
      () => `(${tested()} ?? ${fallback()})`, () => `(${tested()} ?? ${fallback()})`,
      () => { const o = object(); return `(${site(`${o}[1..]`, `cut(${o}, 1, ${o}.len)`)} ?? ${o})` },
      () => { const [x, k] = [pick(['a', 'cell.at', '1', '0']), pick(['c', '3', 'n'])]
        return site(`q[${x} & 7..(${x} & 7) + (${k} & 3)]`, `span(q, ${x} & 7, (${x} & 7) + (${k} & 3))`) },
      () => { const [x, y] = pick([['c', 'c + 2'], ['a & 3', '(b & 3) + 3'], ['w', '(w as u32) + (n & 3)']])
        return site(`q[${x}..${y}]`, `span(q, ${x}, ${y})`) },
    ])()
    const write = () => pick([
      () => `a = ${bound()}`, () => `b = ${bound()}`, () => 'b += 1', () => 'a += 1', () => 'c ^= 1', () => `s = ${there()}`, () => 'cell.at = b', () => 's.len = min(s.len, 2)',
      () => 'cell.xs = s', () => 'move()', () => 'q = spare.ptr', () => 'xs[c & 7] += 5',
    ])()
    const exit = () => `${pick(['break', 'continue'])} when ${pick(['h % 5 == 1', 'a > b', 'c == 2', 'h % 3 == 0'])}`
    const see = (value: string) => `h = h * 31 + ${value}`

    const loop = (over: string, depth: number, at: string | null): string => {
      const k = names++
      const [i, x] = [`i${k}`, `x${k}`]
      const head = pick([`${x}`, `${i}, ${x}`, `${i}, ${x}`, `&${x}`, `${i}, &${x}`])
      const uses = [see(head.includes('&') ? `${x}.*` : x), ...(head.includes('i') ? [see(pick([i, `(a + ${i})`, `(${at ?? 'b'} + ${i})`, `(${i} + ${at ?? '1'})`, `(${i} & 3)`]))] : [])]
      const more = Array.from({ length: below(3) }, () => pick([write, exit, () => statement(depth - 1, true)])())
      const lines = [...uses, ...more].sort(() => random() - 0.5)
      return `for ${head} in ${over} {\n${lines.join('\n')}\n}`
    }
    // What a name bound to a range is used for, only by loops as often as not
    const uses = (r: string, depth: number, at: string | null): string => {
      const loops = random() < 0.5
      return Array.from({ length: 1 + below(3) }, () => pick(loops ? [() => loop(r, depth, at), () => loop(r, depth, at), write] : [
        () => loop(r, depth, at), () => see(`${r}.len`), () => see(`(${r}[${bound()}] ?? 5)`), write, () => see(`size(${r})`), () => see(`(${r}.ptr as u32)`),
        () => `h += if ${r} == s { 3 } else { 1 }`, () => `${r} = s`, () => { const all = `all${names++}`; return `func ${all}() {\n${loop(r, 0, null)}\n}\n${all}()` }, () => `defer note(${r})`, () => `defer note_count(${r}.len)`,
        () => { const rest = `rest${names++}`; return `if let ${rest} = ${r}[1..] {\n${loop(rest, 0, null)}\n}` },
      ])()).join('\n')
    }
    const statement = (depth: number, inLoop: boolean): string => {
      if (depth < 0) return inLoop && random() < 0.3 ? exit() : write()
      const r = `r${names++}`
      return pick([
        () => loop(there(), depth, null), () => loop(there(), depth, null),
        () => { const [o, x] = [object(), pick(VARS)]
          return `if let ${r} = ${site(`${o}[${x}..]`, `cut(${o}, ${x}, ${o}.len)`)} {\n${uses(r, depth, x)}\n}${random() < 0.3 ? ` else {\n${see('7')}\n}` : ''}` },
        () => `if let ${r} = ${tested()} {\n${uses(r, depth, null)}\n}${random() < 0.4 ? ` else {\n${write()}\n${see('9')}\n}` : ''}`,
        () => `if a > 2 {\n${write()}\n} elif let ${r} = ${tested()} {\n${uses(r, depth, null)}\n} else { ${see('4')} }`,
        () => `let ${r} = ${there()}\n${uses(r, depth, null)}`, () => `let ${r} = ${there()}\n${uses(r, depth, null)}`,
        () => `let ${r}: ?[]u32 = ${held()}\nif let ${r}b = ${r} {\n${uses(`${r}b`, depth, null)}\n} else { ${see('6')} }`,
        () => see(`(if ${tested()} ${pick(['==', '!='])} none { 1 } else { 2 })`), () => see(`${there()}.len`), () => see(`size(${there()})`),
        () => see(`(if let ${r} = ${tested()} { ${r}.len } else { 8 })`),
        write,
      ])()
    }
    const text = Array.from({ length: 5 }, () => statement(2, false)).join('\n')
    const of = (part: 1 | 2) => `export memory
data xs = mut [1:u32, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
data more = [70:u32, 80]
data grid = [21:u32, 22, 23, 24]
data cell = mut (xs: (xs, 6:u32): []u32, at: 2:u32)
export global h: u32 = 7
global null: u32 = 0
func cut(s: []u32, a: u32, b: u32) -> ?[]u32 => s[a..b]
func span(p: [*]u32, a: u32, b: u32) -> []u32 => p[a..b]
func size(s: []u32) -> u32 => s.len * 7 + (s.ptr as u32)
func note(s: []u32) { h = h * 33 + s.len }
func note_count(n: u32) { h = h * 35 + n }
export func f(a: u32, b: u32, c: u32, n: u32, w: u8, empty: bool) {
let s: []u32 = if empty { (null as [*]u32, 0) } else { (xs, min(n, 8)) }
let spare: []u32 = more
let whole: []u32 = grid
let q: [*]u32 = xs
func move() { a = b  cell.at = 1 }
${text}
h = h * 31 + a + b * 3 + s.len
}`.replace(/«([^«¦»]*)¦([^«¦»]*)»/g, (_, plain, twin) => (part === 1 ? plain : twin))
    return { plain: of(1), twin: of(2), ranges }
  }

  // (more of them, from another seed: IDIOM_PROGRAMS=1000 IDIOM_SEED=5000)
  const count = Number(process.env.IDIOM_PROGRAMS ?? 150)
  test('random programs', async () => {
    const first = Number(process.env.IDIOM_SEED ?? 1)
    const totals = { ran: 0, refused: 0, ranges: 0, reached: 0, stopped: 0 }
    for (let seed = first; seed < first + count; seed++) {
      const { plain, twin, ranges } = program(seed)
      const refused = [plain, twin].map((source) => {
        const parsed = parse(source)
        if (parsed.errors.length > 0) throw new Error(`seed ${seed}: ${parsed.errors[0].message}\n${source}`)
        return typecheck(parsed.module!, { source }).errors.map((e) => `${e.message} at ${source.slice(e.offset, e.offset + 40)}`)
      })
      // (constant bounds past an array's end are refused where they are known)
      if (refused[0].length > 0 && refused[0].every((e) => /out of bounds/.test(e))) { totals.refused++; continue }
      if (refused[0].length + refused[1].length > 0) throw new Error(`seed ${seed}: ${refused[0][0] ?? `twin: ${refused[1][0]}`}\n${plain}`)
      const modules = await Promise.all([plain, twin].map(async (source) => {
        const e = (await run(source)) as unknown as { memory: WebAssembly.Memory; h: WebAssembly.Global; f(...args: number[]): void }
        return { e, initial: new Uint8Array(e.memory.buffer).slice(0, 1024) }
      }))
      totals.ran++
      totals.ranges += ranges
      const random = rng(seed * 7919)
      const value = (small: boolean) => (small ? Math.floor(random() * 7) : [0, 1, 2, 3, 8, 2 ** 31, 2 ** 32 - 1][Math.floor(random() * 7)])
      for (let run = 0; run < 16; run++) {
        const small = run % 4 !== 0
        const args = [value(small), value(small), value(small), value(true), Math.floor(random() * 5), run % 8 === 7 ? 1 : 0]
        const [x, y] = modules.map(({ e, initial }) => {
          const memory = new Uint8Array(e.memory.buffer)
          memory.set(initial)
          e.h.value = 7
          let trapped = false
          try { e.f(...args) } catch (error) {
            if (!(error instanceof WebAssembly.RuntimeError)) throw error
            trapped = true
          }
          return { trapped, h: (e.h.value as number) >>> 0, memory: memory.slice(0, 1024).join() }
        })
        if (x.trapped !== y.trapped || x.h !== y.h || x.memory !== y.memory) throw new Error(`seed ${seed}, f(${args.join(', ')}): the program and its twin differ: ${x.trapped}/${x.h} and ${y.trapped}/${y.h}\n${plain}\n=== twin\n${twin}`)
        if (x.trapped) totals.stopped++
        else totals.reached++
      }
    }
    if (process.env.IDIOM_PROGRAMS) console.log(totals)
    expect(totals.ran).toBeGreaterThan(count * 0.8)
    expect(totals.reached).toBeGreaterThan(count * 8)
  }, 60_000 + count * 400)
})

describe('a loop loads each element once (#701)', () => {
  const loads = (wat: string) => wat.match(/\([if]\d+\.load/g)?.length ?? 0

  test('in every form of loop over every kind of sequence', () => {
    // How many registers an element of each type is loaded into
    const types = { u8: 1, i8: 1, u16: 1, i16: 1, u32: 1, i32: 1, u64: 1, i64: 1, 'u32#7': 1, '*u8': 1, '*[!]u8': 1, f32: 1, f64: 1, u128: 2, '[]u8': 2, '(a: u8, b: u32)': 2, '[3]u16': 3 }
    for (const [type, parts] of Object.entries(types)) {
      for (const [params, over] of [[`s: []${type}`, 's'], [`s: *[4]${type}`, 's'], [`s: []${type}, a: u32, b: u32`, 's[a..b] ?? []'], [`s: []${type}`, 's[1..] ?? s'], ...(parts === 1 && type[0] !== 'f' ? [[`s: *[!]${type}`, 's']] : [])]) {
        for (const [named, wanted] of [['x', parts], ['i, x', parts], ['_', 0], ['i, _', 0], ['&x', 0]] as const) {
          const wat = body(`func f(${params}) -> u32 {\nlet n: u32 = 0\nfor ${named} in ${over} {\n${named.includes('x') ? 'let y = x' : ''}\nn += 1\n}\nreturn n\n}`, 'f')
          // (one that ends at a zero reads each to see whether it is one)
          expect([type, params, named, loads(wat)]).toEqual([type, params, named, params.includes('[!]' + type) ? 1 : wanted])
        }
      }
    }
    expect(loads(body('func f(z: *[!]u16) -> u32 => cstr_len(z)', 'f'))).toBeLessThanOrEqual(1)
  })

  test('up to the zero of a terminated array, with its sign and all of its bits', async () => {
    const e = await run(`export memory
data bytes: *[!]i8 = [-1, 2, -128, 127]
data wide: *[!]u64 = [1, 0x100000000, 0xFFFFFFFFFFFFFFFF]
data words: *[!]*[!]u8 = ["ab", "", "xyz"]
data zero: *[!]u16 = []
export func signed() -> i32 { let n: i32 = 0  for x in bytes { n = n * 2 + (x as i32) }  return n }
export func high() -> u64 { let n: u64 = 0  for i, x in wide { n = n ^ (x * (i as u64 + 2)) }  return n }
export func nested() -> u32 { let n: u32 = 0  for w in words { n = n * 10 + 1  for c in w { n += c as u32 } }  return n }
export func empty() -> u32 { let n: u32 = 7  for i, x in zero { n = x as u32 + i }  return n }
export func leaves(stop: i8) -> u32 {
  let n: u32 = 0
  for i, x in bytes {
    continue when x == 2
    break when x == stop
    n += i + 1
  }
  return n
}`)
    expect(e.signed()).toBe(((-1 * 2 + 2) * 2 - 128) * 2 + 127)
    expect(BigInt.asUintN(64, e.high() as unknown as bigint)).toBe(BigInt.asUintN(64, 2n ^ (3n << 32n) ^ (0xffffffffffffffffn * 4n)))
    expect(e.nested()).toBe(((1 + 97 + 98) * 10 + 1) * 10 + 1 + 120 + 121 + 122)
    expect(e.empty()).toBe(7)
    expect([e.leaves(9), e.leaves(-128), e.leaves(-1)]).toEqual([8, 1, 0])
  })
})

describe('a fill is the loop it stands for (#615, #625)', () => {
  // An element type, and values that are no one byte: a constant, a local, a
  // sum, what a call gives, and what lies in the range that is filled
  const TYPES: Record<string, string[]> = {
    u8: ['7', 'x as u8', '(x + 1) as u8', 'next() as u8', 'p[1]'],
    u16: ['7', 'x as u16', 'next() as u16', 'p[1]'],
    u32: ['7', 'x', 'x + 1', 'next()', 'p[1]', 'g'],
    i64: ['7', '(x as i64) << 33', 'next() as i64', 'p[1]'],
    f32: ['1.5', 'x to f32', 'p[1]'],
    f64: ['1.5', 'x to f64', 'p[1]'],
    u128: ['7', 'x as u128', 'p[1]'],
    '(a: u8, b: u32)': ['(1, 2)', '(x as u8, x)', '(3, next())', 'p[1]'],
    '[3]u16': ['[1, 2, 3]', '[x as u16, 7, x as u16]', 'p[1]'],
    '[]u8': ['"ab"', 'name', 'p[1]'],
  }
  const WIDTHS: Record<string, number> = { u8: 1, u16: 2, u32: 4, i64: 8, f32: 4, f64: 8, u128: 16, '(a: u8, b: u32)': 5, '[3]u16': 6, '[]u8': 8 }
  // The range, the parameters it takes, and how many elements it has
  const RANGES: [range: string, count: string][] = [['p[..n]', 'n'], ['p[..k]', 'k'], ['p[..n & 3]', 'n & 3'], ['p[0..3]', '3'], ['p[..1]', '1'], ['p[..0]', '0'], ['all[..]', '4'], ['s[..]', 's.len'], ['s[..n]', 'n']]
  const forms = Object.entries(TYPES).flatMap(([type, values]) => values.flatMap((value) => RANGES.map(([range, count]) => {
    const [object] = range.split('[')
    const params = `p: [*]mut ${type}, n: u32, x: u32, k: u32#5${value === 'name' ? ', name: []u8' : ''}${object === 'all' ? `, all: *mut [4]${type}` : ''}${object === 's' ? `, s: []mut ${type}` : ''}`
    // (what the fill tests too: that the range fits, or that the bytes of a
    // count that nothing bounds do)
    const width = WIDTHS[type]
    const fits = range === 's[..n]' ? 'assert n <= s.len\n' : range === 'p[..n]' && width > 1 ? `if n > ${Math.floor(0xffffffff / width)} { unreachable }\n` : ''
    const at = object === 's' ? 's.ptr[i]' : `${object}[i]`
    return { what: `${range} = ${value} of ${type}`, args: { name: value === 'name', all: object === 'all', s: object === 's' },
      fill: `(${params}) { ${range} = ${value} }`, loop: `(${params}) {\n${fits}let v: ${type} = ${value}\nfor i in ${count} { ${at} = v }\n}` }
  })))
  const source = `export memory
global g: u32 = 5
func next() -> u32 { g += 1  return g }
export func start() { g = 5 }
${forms.flatMap(({ fill, loop }, i) => [`export func fill${i}${fill}`, `export func loop${i}${loop}`]).join('\n')}`

  test('it writes what the loop writes, whatever is filled, with what, and however many', async () => {
    const e = await run(source)
    const memory = new Uint8Array((e.memory as unknown as WebAssembly.Memory).buffer)
    const made = (f: string, args: number[]) => {
      for (let i = 0; i < 512; i++) memory[i] = i * 37 + 11
      e.start()
      let trapped = false
      try { e[f](...args) } catch { trapped = true }
      return `${trapped} ${memory.slice(0, 512).join()}`
    }
    forms.forEach(({ what, args }, i) => {
      for (const n of [0, 1, 4, 5]) {
        const given = [64, n, 0xfffe, Math.min(n, 4), ...(args.name ? [8, 3] : []), ...(args.all ? [64] : []), ...(args.s ? [64, 4] : [])]
        expect([what, n, made(`fill${i}`, given)]).toEqual([what, n, made(`loop${i}`, given)])
      }
    })
  })

  test('it is no bigger than the loop, with the test of a count that nothing bounds', async () => {
    // (after each function is the one its export calls it through)
    const sizes = codeSizes(await wasmOfSource(source)).slice(-4 * forms.length).filter((_, i) => i % 2 === 0)
    // (a debug build of a range written with no elements stores nothing, and
    // still sets the locals it would store from)
    expect(forms.flatMap(({ what }, i) => (!what.startsWith('p[..0]') && sizes[2 * i] > sizes[2 * i + 1] ? [`${what}: ${sizes[2 * i]} > ${sizes[2 * i + 1]}`] : []))).toEqual([])
  })
})
