// Tables of written numbers: how they are read, and how many different ones
// there may be (reference 3.3, #697).

import { describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

const errorsOf = (source: string) => {
  const parsed = parse(source)
  if (!parsed.module) return parsed.errors.map((e) => e.message)
  return typecheck(parsed.module, { includeTests: false }).errors.map((e) => e.message)
}

// An index and a repeat's value are read as an Expr, an element and an
// argument by the rule for a literal where it can be: the same tree, with the
// same places, at the same offset of the source.
describe('a literal in a list is the expression it is elsewhere', () => {
  const read = (source: string) => {
    const { module, errors } = parse(source, { startRule: 'Expr' })
    return module ? { module: module as any } : { error: errors.map((e) => [e.shortMessage, e.span]) }
  }
  for (const literal of [
    '1', '0', '-1', '- 1', '-0', '--1', '- -1', '0x1F', '-0x1f', '0b101', '007', '340282366920938463463374607431768211455',
    '1.5', '-1.5', '-0.0', '0.1', '-0.1', '1.5e3', '-2.5e-3', '16777217.0', '-16777217.0',
    "'a'", "-'a'", "'\\n'", '"text"', '-"text"', 'x"00ff"', 'true', '-true', 'false', 'none', '-none',
    '1:u8', '-1:i8', '-1 as i8', '1 + 2', '-1 - 2', '(-1)', '1 // a comment\n', '-1 ?? 2', 'x', '-x', 'truest', 'Red', '1.abs()',
    '12a', '-12a', '0o17', '1e5', "''", "'ab'", '1.0e999', '1 2', '-', '1..2',
  ]) {
    test(literal, () => {
      const whole = read(`[${literal}; 2]`)
      const element = read(`[${literal}, 2]`)
      if (!whole.module || !element.module) {
        expect(!!element.module).toBe(!!whole.module)
        return
      }
      expect(element.module.elements[0]).toEqual(whole.module.value)
      const index = read(`f[${literal}]`).module.index
      expect(read(`f(${literal})`).module.args[0]).toEqual({ kind: 'Arg', name: null, value: index, span: index.span })
      expect(read(`f(${literal}, 2)`).module.args[0].value).toEqual(index)
      expect(read(`f(x:${literal})`).module.args[0].value).toEqual(read(`fgh[${literal}]`).module.index)
    })
  }

  test('a malformed number has its own error in a list too', () => {
    for (const list of ['[1, 12a]', '[12a, 1]', '(1, -12a)', '(x: 12a, y: 1)', 'f(12a)']) {
      expect(parse(list, { startRule: 'Expr' }).errors.map((e) => e.shortMessage)).toEqual([
        '12a is no number: a number is digits, and a name cannot start with one',
      ])
    }
  })
})

// A keyword that the list of them lacks would be a name.
test('the list of keywords has each rule of a keyword', () => {
  const grammar = readFileSync(new URL('./encantis-grammar.ohm', import.meta.url), 'utf8')
  const list = [...(/^  keyword = \(([^)]*)\) ~identChar$/m.exec(grammar)?.[1] ?? '').matchAll(/"(\w+)"/g)].map((m) => m[1])
  // (assert is a name wherever it starts no statement, and brand wherever
  // it starts no type declaration's body)
  const rules = [...grammar.matchAll(/^  (\w+) = "(\w+)" ~identChar$/gm)].map((m) => m[2]).filter((word) => word !== '_' && word !== 'assert' && word !== 'brand')
  expect(list.length).toBeGreaterThan(30)
  expect(list.toSorted()).toEqual(rules.toSorted())
  // The first that matches is taken: `in` before `inline` would hide it
  for (const [i, word] of list.entries()) expect(list.slice(0, i).filter((before) => word.startsWith(before))).toEqual([])
  for (const word of list) expect(parse(`func f() { let ${word} = 1 }`).module).toBeNull()
})

describe('a table holds as many different numbers as are written', () => {
  const N = 300
  const ints = Array.from({ length: N }, (_, i) => i * 7 + 1)
  const head = 'type P = (x: i16, y: i16)\nfunc count(comptime T: type, s: []T) -> u32 => s.len\nfunc sum(s: []u32) -> u32 => s.len\n'
  for (const [what, source] of [
    ['an array', `data t: *[${N}]u32 = [${ints}]`],
    ['a slice', `data t: []u32 = [${ints}]`],
    ['a many-pointer', `data t: [*]u32 = [${ints}]`],
    ['a writable array', `data t: *mut [${N}]u32 = mut [${ints}]`],
    ['floats', `data t: *[${N}]f32 = [${ints.map((n) => `${n}.5`)}]`],
    ['rows', `data t: *[2][${N}]u32 = [[${ints}], [${ints}]]`],
    ['tuples', `data t: *[${N}]P = [${ints.map((n) => `(${n}, ${-n})`)}]`],
    ['named fields', `data t: *[${N}]P = [${ints.map((n) => `(x: ${n}, y: ${-n})`)}]`],
    ['arrays in a tuple', `data t: *(a: [${N}]u16, b: u8) = ([${ints}], 1)`],
    ['no type written', `data t = [${ints}]`],
    ['a value', `func f() -> u32 {\n  let t: [${N}]u32 = [${ints}]\n  return t[0]\n}`],
    ['an argument', `func f() -> u32 => sum(&[${ints}])`],
    ['an argument of a generic', `func f() -> u32 => count(&[${ints}])`],
  ]) {
    test(what, () => expect(errorsOf(head + source)).toEqual([]))
  }

  // Each element once brought the values of all of them
  test('also where their type is inferred', () => {
    const many = Array.from({ length: 20000 }, (_, i) => i)
    const pairs = 'func pairs(comptime T: type, s: [](a: T, b: T)) -> u32 => s.len\n'
    for (const call of [`count(&[${many}])`, `(&[${many}]).count()`, `pairs(&[${many.map((n) => `(${n}, ${n + 1})`)}])`]) {
      expect(errorsOf(`${head}${pairs}func f() -> u32 => ${call}`)).toEqual([])
    }
  }, 60000)

  test('a number that does not fit is refused where it stands', () => {
    const source = `data t: *[${N}]u8 = [${ints}]`
    const { errors } = typecheck(parse(source).module!, { includeTests: false })
    const large = ints.filter((n) => n > 255)
    expect(errors.map((e) => e.message)).toEqual(large.map((n) => `cannot assign int(${n}) to u8`))
    expect(errors[0].offset).toBe(source.indexOf(String(large[0])))
  })

  test('a message gives the first few of them', () => {
    expect(errorsOf(`func f() -> u32 {\n  let t: u32 = [${ints}]\n  return t\n}`)).toEqual([
      `cannot assign [${N}]int(1|8|15|22|29|36|43|50|... ${N} values) to u32`,
    ])
  })

  test('an operator is evaluated for at most 256', () => {
    const pick = (n: number) => `func f(i: u32) -> i32 => ([${ints.slice(0, n)}])[0] + 1\n`
    expect(errorsOf(pick(256))).toEqual([])
    const chain = (n: number) => `func f(p: u32) -> i32 => (${Array.from({ length: n }, (_, i) => `${i ? 'elif' : 'if'} p == ${i} { ${i} }`).join(' ')} else { 9999 }) + 1\n`
    expect(errorsOf(chain(255))).toEqual([])
    expect(errorsOf(chain(256))).toEqual(['too many values: write a type'])
  })

  test('the bytes are those of the table with its first number typed', async () => {
    const table = (first: string) => `data t: *[${N}]u32 = [${first}, ${ints.slice(1)}]\nexport func f(i: u32#${N}) -> u32 => t[i]\nexport memory 1\n`
    const [plain, typed] = await Promise.all([wasmOfSource(table('1')), wasmOfSource(table('1:u32'))])
    expect(Buffer.from(plain).equals(Buffer.from(typed))).toBe(true)
  })
})
