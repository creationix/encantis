// `while let p = value { }` is `loop { if let p = value { } else { break } }`

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

const errs = (source: string) => typecheck(parse(source).module!, { source }).errors.map((e) => e.message)

const TYPES = `type Node = (next: ?*Node, v: u32)
enum Step { Go(by: u32), Skip, Stop(why: u8) }
func step(n: u32) -> Step => if n < 5 { Go(2) } elif n == 6 { Skip } else { Stop(1) }
data xs = mut [1:u32, 2, 3, 4]
export memory
`

// What is tested, the body, and what the function is given
const CASES: [test: string, body: string][] = [
  ['n = at', 't += n.v  at = n.next'],
  ['n = at', 'at = n.next  continue when n.v == 3  break when n.v == 9  t += n.v'],
  ['n = at', 'return n.v when n.v == t  at = n.next'],
  ['n = at', 'defer note()  at = n.next  break when n.v == 2'],
  ['x = s[t]', 't += x'],
  ['r = s[t..]', 't += r.len'],
  ['p = &s[t]', 'p.* = 0  t += 1'],
  ['Go(by) = step(t)', 't += by'],
  ['Stop(_) = step(t)', 't -= 1'],
  ['Skip = step(t)', 't += 1'],
  ['n = at', 'while let m = n.next { t += m.v  break }  at = n.next  for i in 3 { break when i == t }'],
  ['n = at', 'do out { break out when n.v == 1  t += 1 }  at = n.next'],
]

const program = (loop: string) => `${TYPES}func note() { xs[0] = 1 }
export func f(at: ?*Node, s: []mut u32, t: u32) -> u32 {
  ${loop}
  return t
}`

describe('while let', () => {
  for (const [tested, body] of CASES) {
    test(`while let ${tested} { ${body} }`, async () => {
      const [short, long] = await Promise.all([`while let ${tested} { ${body} }`, `loop { if let ${tested} { ${body} } else { break } }`].map((loop) => wasmOfSource(program(loop))))
      expect(short).toEqual(long)
    })
  }

  test('the same in an instance of a generic and in a nested function', async () => {
    const source = (loop: (test: string, body: string) => string) => `type List = (next: ?*List, v: u32)
export memory
func last(comptime T: type, at: T, next: (T) -> ?T) -> T => at
func count(comptime n: u32, at: ?*List) -> (t: u32) {
  t = 0
  func walk() { ${loop('a = at', 't += n  at = a.next')} }
  walk()
}
export func f(at: ?*List) -> u32 => count(3, at) + count(5, at)`.replace(/func last.*\n/, '')
    const [short, long] = await Promise.all([(t: string, b: string) => `while let ${t} { ${b} }`, (t: string, b: string) => `loop { if let ${t} { ${b} } else { break } }`].map((loop) => wasmOfSource(source(loop))))
    expect(short).toEqual(long)
  })

  test('its errors name it', () => {
    const said: [string, string[]][] = [
      ['while let x = t { }', ['while let requires an optional expression or bounds-checked index']],
      ['while let e = step(t) { }', ['while let requires an optional expression or bounds-checked index: Step is an enum, taken apart with a variant pattern, while let Go = ...']],
      ['while let t = at { }', [`'t' is already declared: a while let binding cannot reuse the name of a parameter (first declared at 7:41)`]],
      ['while let n = at { for n in 3 { } }', [`'n' is already declared: a loop variable cannot reuse the name of a while let binding in scope (first declared at 8:13)`]],
      ['while let Rest(x) = step(t) { }', [`Step has no variant 'Rest': its variants are Go, Skip and Stop`]],
      ['while let x = s.ptr[0] { }', ['while let has nothing to check here: [*]mut u32 has no length, so its index is never checked — index it directly']],
    ]
    for (const [loop, wanted] of said) expect([loop, errs(program(loop))]).toEqual([loop, wanted])
  })

  test('what the body alone assigns may be unassigned after it, and its name is gone', () => {
    expect(errs(program('let y: u32\n  while let n = at { y = n.v  at = n.next }\n  t = y'))).toEqual([`'y' may be unassigned here: assign it on every path before reading it`])
    expect(errs(program('while let n = at { at = n.next }\n  t = n.v'))).toEqual([`unknown identifier 'n' — did you mean 's'?`])
  })

  test('nothing follows its block', () => {
    for (const rest of ['else { }', 'elif t == 1 { }']) expect([rest, parse(program(`while let n = at { at = n.next } ${rest}`)).module]).toEqual([rest, null])
  })
})
