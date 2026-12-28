// The checks of stack.ents, shown to catch what they are for: each program
// makes one mistake, which its test doesn't see without the checks and fails
// for with them.

import { describe, expect, test } from 'bun:test'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { runTestsOfSource } from '@encantis/compiler/test-utils'

const library: Record<string, string> = {}
for (const name of ['stack.ents', 'vec.ents']) library[name] = await readFile(join(import.meta.dir, name), 'utf8')

const imports = `
import "./stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc" func alloc(n: u32) -> u32
  "extend" func extend(n: u32) -> u32
  "checks_on" func checks_on() -> u32
  "all_freed" func all_freed(start: u32)
)
import "./vec" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
  "items" func items(comptime T: type, v: *Vec(T)) -> []T
)
`

// Which of the two tests fail: the body alone, and with the checks around it
async function failing(declarations: string, body: string): Promise<string[]> {
  const { failed } = await runTestsOfSource(`${imports}${declarations}
test "unchecked" {
${body}
}
test "checked" {
  let start = checks_on()
  defer all_freed(start)
${body}
}
`, library)
  return failed
}

const mistakes: [name: string, declarations: string, body: string][] = [
  ['a slice used after its scope', `
func squares(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 4)
  for i in n {
    v.push(i * i)
  }
  return v.items()
}`, '  assert squares(4).ptr[3] == 9'],
  ['a slice read from freed memory, whose length and pointer are junk', `
func name() -> *[]u8 {
  let scope = mark()
  defer reset(scope)
  let p = alloc(sizeof([]u8)) as *mut []u8
  p.* = "abc"
  return p
}`, `
  let s = name().*
  let total: u32 = 0
  for c in s {
    total += c
  }
  assert total == 294`],
  ['a pointer in freed memory, followed', `
type Node = (value: u32, next: ?*Node)
data last: *Node = (2, none)
func list() -> *Node {
  let scope = mark()
  defer reset(scope)
  let n = alloc(sizeof(Node)) as *mut Node
  n.* = (1, last)
  return n
}`, `
  // Nothing is asserted: following it traps
  if let next = list().next {
    let value = next.value
    assert value == value
  }`],
  ['an index read from freed memory, used with no check', `
data table = [5:u32, 6, 7, 8]
func found() -> *u32 {
  let scope = mark()
  defer reset(scope)
  let i = alloc(4) as *mut u32
  i.* = 2
  return i
}`, `
  let xs = table as [*]u32
  let x = xs[found().*]
  assert x == x`],
  ['a float read from freed memory', `
func half(x: f32) -> *f32 {
  let scope = mark()
  defer reset(scope)
  let p = alloc(4) as *mut f32
  p.* = x * 0.5
  return p
}`, '  assert half(3.0).* < 2.0'],
  ["alloc's bytes taken for zeros", `
func count() -> u32 {
  let scope = mark()
  defer reset(scope)
  let n = (alloc(64) + 32) as *mut u32
  n.* += 1
  return n.*
}`, '  assert count() == 1'],
  ['a scope left open', `
func scratch() -> u32 {
  let scope = mark()
  let p = alloc(4) as *mut u32
  p.* = 7
  return p.* when p.* == 7         // the reset below is not reached
  reset(scope)
  return 0
}`, '  assert scratch() == 7'],
  ['a scope left open, in a test that returns early', 'func leaks() -> u32 => alloc(8)', `
  leaks()
  return when mark() != 0
  assert false`],
  // A push that grows a Vec allocates in the innermost open scope, so the
  // storage of a Vec made before the mark is above it (#796)
  ['a Vec of an outer scope, extended inside an inner one', `
func add_more(v: *mut Vec(u32)) {
  let scope = mark()
  defer reset(scope)
  v.push(12)                  // full: it grows, above the mark
}`, `
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 2)
  v.push(10)
  v.push(11)
  add_more(v)
  assert v.len == 3 && v.ptr[2] == 12`],
  ['a Vec of an outer scope, copied inside an inner one: every element is lost', `
func add_more(v: *mut Vec(u32)) {
  let scope = mark()
  defer reset(scope)
  v.push(12)                  // full, and not at the top: it is copied above the mark
}`, `
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 2)
  v.push(10)
  v.push(11)
  extend(8)                   // v is no longer at the top of the stack
  add_more(v)
  assert v.len == 3 && v.ptr[0] == 10 && v.ptr[2] == 12`],
]

describe('each mistake is caught with the checks on, and not without', () => {
  for (const [name, declarations, body] of mistakes) {
    test(name, async () => {
      expect(await failing(declarations, body)).toEqual(['checked'])
    })
  }
})

const correct: [name: string, declarations: string, body: string][] = [
  ['nested scopes, with a result allocated before the scope', `
func inner(n: u32) -> u32 {
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 1)
  for i in n {
    v.push(i)
  }
  let total: u32 = 0
  for x in v.items() {
    total += x
  }
  return total
}
func totals(n: u32) -> *Vec(u32) {
  let out = vec(u32, n)
  let scope = mark()
  defer reset(scope)
  extend(3)
  for i in n {
    out.push(inner(i) + inner(i))
  }
  return out
}`, `
  let scope = mark()
  defer reset(scope)
  let out = totals(5).items()
  assert out.len == 5
  assert out.ptr[0] == 0 && out.ptr[4] == 12`],
  ['a Vec that grows at the top, and one that is copied', '', `
  let scope = mark()
  defer reset(scope)
  let a = vec(u32, 1)
  for i in 100 {
    a.push(i)
  }
  let b = vec(u32, 1)
  for x in a.items() {
    b.push(x)
    a.push(x)
  }
  assert a.items().ptr[99] == 99 && a.items().ptr[199] == 99
  assert b.items().ptr[99] == 99`],
  ['one mark rewound to many times', '', `
  let scope = mark()
  defer reset(scope)
  let best = alloc(4) as *mut u32
  best.* = 0
  let pass = mark()
  for i in 50 {
    let p = alloc(i * 4 + 4) as [*]mut u32
    p[i] = i
    best.* = max(best.*, p[i])
    reset(pass)
  }
  reset(pass)
  assert best.* == 49`],
  ['a Vec of an outer scope with its room before the mark, pushed to inside it', `
func add_more(v: *mut Vec(u32)) {
  let scope = mark()
  defer reset(scope)
  v.push(12)                  // room left: nothing is allocated, and the Vec stays
}`, `
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 4)
  v.push(10)
  v.push(11)
  add_more(v)
  assert v.len == 3 && v.cap == 4 && v.ptr[2] == 12`],
]

describe('a correct program passes with the checks on', () => {
  for (const [name, declarations, body] of correct) {
    test(name, async () => {
      expect(await failing(declarations, body)).toEqual([])
    })
  }
})

test('a test that traps with a scope open fails alone: the next takes a start of its own', async () => {
  const source = (name: string, body: string) => `test "${name}" {
  let start = checks_on()
  defer all_freed(start)
  let scope = mark()
  defer reset(scope)
  extend(10)
  ${body}
}`
  const { failed } = await runTestsOfSource([imports, source('traps', 'assert false'), source('passes', '')].join('\n'), library)
  expect(failed).toEqual(['traps'])
})

test('a reset above the top traps, checks or not: an outer mark before an inner one, or no mark', async () => {
  const { ran, failed } = await runTestsOfSource(`${imports}
test "the inner mark after the outer one" {
  let outer = mark()
  extend(4)
  let inner = mark()
  reset(outer)
  reset(inner)
}
test "above the top" { reset(mark() + 1) }
test "below the stack" { reset(0) }
test "one mark twice, and the top" {
  let scope = mark()
  extend(4)
  reset(mark())
  reset(scope)
  reset(scope)
}`, library)
  expect(ran.length).toBe(4)
  expect(failed).toEqual(['the inner mark after the outer one', 'above the top', 'below the stack'])
})
