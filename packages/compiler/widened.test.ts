// The warning for arithmetic that is widened after it can have wrapped
// (reference 2.10, #535): where it is given, where it is not, and what
// writing either thing it offers does.
import { describe, expect, test } from 'bun:test'
import { Glob } from 'bun'
import { join } from 'node:path'
import { type Fix, type TypeCheckResult, typecheck, typecheckProgram } from './checker'
import { loadModule } from './loader'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

function check(source: string) {
  const parsed = parse(source)
  if (!parsed.module) throw new Error(parsed.errors[0].message)
  return typecheck(parsed.module, { source })
}
const LATE = 'can wrap before it widens'
function late(source: string): TypeCheckResult['warnings'] {
  const { errors, warnings } = check(source)
  expect(errors.map((e) => `${source}: ${e.message}`)).toEqual([])
  return warnings.filter((w) => w.message.includes(LATE))
}
const messages = (source: string) => late(source).map((w) => w.message)
const apply = (source: string, fix: Fix) => [...fix.edits].reverse().reduce((s, e) => s.slice(0, e.start) + e.text + s.slice(e.end), source)

// A function body for its parameters and result, what is widened too late in
// it, and the two things to write instead
const LOST: [signature: string, body: string, first: string, kept: string][] = [
  ['(a: u8) -> u32', 'a * a', '(a as u32) * a', '(a * a) as u8'],
  ['(a: u8) -> u16', 'a * 3', '(a as u16) * 3', '(a * 3) as u8'],
  ['(a: u8) -> u16', '3 * a', '3 * (a as u16)', '(3 * a) as u8'],
  ['(a: i32, b: i32) -> i64', 'a * b', '(a as i64) * b', '(a * b) as i32'],
  ['(a: u8, b: u8) -> i32', 'a + b', '(a as i32) + b', '(a + b) as u8'],
  ['(a: i8, b: i8) -> i32', 'a - b', '(a as i32) - b', '(a - b) as i8'],
  ['(a: u32, b: u32) -> i64', 'a - b', '(a as i64) - b', '(a - b) as u32'],
  ['(a: u8) -> i32', '1 - a', '1 - (a as i32)', '(1 - a) as u8'],
  ['(a: u8) -> i32', '-a', '-(a as i32)', '(-a) as u8'],
  ['(a: u32, n: u32) -> u64', 'a << n', '(a as u64) << n', '(a << n) as u32'],
  ['(n: u32) -> i64', '1 << n', '1:i64 << n', '(1 << n) as i32'],
  ['(n: u32) -> u64', '1:u32 << n', '1:u64 << n', '(1:u32 << n) as u32'],
  // As an operand of a wider one, and of a comparison
  ['(t: i64, a: i32, b: i32) -> i64', 't + a * b', 't + (a as i64) * b', 't + (a * b) as i32'],
  ['(t: i64, a: i32, b: i32) -> bool', 't < a * b', 't < (a as i64) * b', 't < (a * b) as i32'],
  // Several operations in one type
  ['(a: i32, b: i32, c: i32, d: i32) -> i64', 'a * b - c * d', '(a as i64) * b - (c as i64) * d', '(a * b - c * d) as i32'],
  ['(a: i32, b: i32) -> i64', '(a + b) * 3', '((a as i64) + b) * 3', '((a + b) * 3) as i32'],
  ['(a: i32, b: i32) -> i64', '(a + b) * (a - b)', '((a as i64) + b) * ((a as i64) - b)', '((a + b) * (a - b)) as i32'],
  ['(a: i32, b: i32) -> i64', 'a * b + 1', '(a as i64) * b + 1', '(a * b + 1) as i32'],
  ['(a: i32, b: i32) -> i64', 'a / b * a', '((a / b) as i64) * a', '(a / b * a) as i32'],
  // Under a negation, which changes nothing of what its operand lost
  ['(a: i32, b: i32) -> i64', '-(a + b)', '-((a as i64) + b)', '(-(a + b)) as i32'],
  ['(a: i8) -> i16', '-(a << 1)', '-((a as i16) << 1)', '(-(a << 1)) as i8'],
  ['(a: i16, b: i16) -> i64', '-(if a > 3 { b * a } else { a + a })', '-(if a > 3 { (b as i64) * a } else { (a as i64) + a })', '(-(if a > 3 { b * a } else { a + a })) as i16'],
  // In a branch of an operand
  ['(c: bool, a: i32, b: i32) -> i64', '(if c { a * b } else { 1 }) + b', '(if c { (a as i64) * b } else { 1 }) + b', '((if c { a * b } else { 1 }) + b) as i32'],
  ['(c: bool, a: i32, b: i32) -> i64', '(if c { a * b } else { b }) + 1', '(if c { (a as i64) * b } else { b }) + 1', '((if c { a * b } else { b }) + 1) as i32'],
  // In a branch, and in parentheses
  ['(c: bool, a: u8) -> u32', 'if c { a * a } else { 7 }', 'if c { (a as u32) * a } else { 7 }', 'if c { (a * a) as u8 } else { 7 }'],
  ['(a: u8) -> u32', '(a * a)', '((a as u32) * a)', '((a * a) as u8)'],
]

describe('arithmetic widened after it can wrap', () => {
  test('says what it is computed as, and both things to write', () => {
    expect(messages('export func f(a: u8) -> u32 => a * a')).toEqual([
      'a * a is computed as u8 and can wrap before it widens to u32: write (a as u32) * a, or (a * a) as u8 if the wrap is meant',
    ])
  })

  test('what it offers silences it, and the second keeps the bytes', async () => {
    for (const [signature, body, first, kept] of LOST) {
      const source = `export func f${signature} => ${body}`
      const [warning, ...more] = late(source)
      expect([body, warning?.fixes?.map((fix) => apply(source, fix))]).toEqual([body, [first, kept].map((b) => `export func f${signature} => ${b}`)])
      expect(more).toEqual([])
      for (const b of [first, kept]) expect([b, messages(`export func f${signature} => ${b}`)]).toEqual([b, []])
      const bytes = (b: string) => wasmOfSource(`export func f${signature} => ${b}`)
      expect([body, Buffer.from(await bytes(kept)).equals(Buffer.from(await bytes(body)))]).toEqual([body, true])
    }
  })

  test('wherever a value widens', () => {
    const inside = (body: string, more = '') => messages(`func take(x: u32) -> u32 => x\ntype P = (x: u32, y: u8)\n${more}export func f(a: u8, b: u8) -> u32 ${body}`).length
    expect(inside('{ let x: u32 = a * b  return x }')).toBe(1)
    expect(inside('{ let x: u32 = 0  x = a * b  return x }')).toBe(1)
    expect(inside('{ let x: u32 = 0  x += a * b  return x }')).toBe(1)
    expect(inside('{ return a * b }')).toBe(1)
    expect(inside('=> take(a * b)')).toBe(1)
    expect(inside('=> (a * b).take()')).toBe(1)
    expect(inside('=> P(a * b, a * b).x')).toBe(1)
    expect(inside('=> max(a * b, 7:u32)')).toBe(1)
  })

  test('a long one is not written out', () => {
    const name = 'a_name_that_is_rather_long_for_an_operand'
    expect(messages(`export func f(${name}: u8) -> u32 => ${name} * ${name}`)).toEqual([
      'this is computed as u8 and can wrap before it widens to u32: widen its operands first, or write as u8 after it if the wrap is meant',
    ])
  })

  test('nothing is said where nothing is lost', () => {
    for (const code of [
      // Nothing is widened, or a variable was given it first
      '(a: u8) -> u8 => a * a',
      '(a: u8) -> u32 { let v = a * a  return v }',
      // A conversion or a type says that it is meant
      '(a: u8) -> u32 => (a * a) as u8',
      '(a: u8) -> u32 => (a * a):u8',
      // Ranges, and the types that were cast, rule it out
      '(a: u8#16, b: u8#16) -> u32 => a * b',
      '(a: u8) -> u32 => (a & 15) * 17',
      '(a: u8) -> u32 { return 0 when a > 100  return a * 2 }',
      '(a: u8, b: u8) -> u64 => (a as u32) * b',
      '(a: i16, b: i16) -> i64 => (a as i32) * b',
      '(a: i16, b: i16) -> i64 => (a as i32) * b + (b as i32) * 3',
      '(n: u32#32) -> u64 => 1:u32 << n',
      // A comparison does
      '(a: u32, b: u32) -> i64 { return 0 when a < b  return a - b }',
      '(a: u32, b: u32) -> i64 => if b <= a { a - b } else { 0 }',
      // A step by a constant
      '(a: u32) -> u64 => a + 1',
      '(a: i32) -> i64 => a - 1',
      '(c: u8) -> i32 => c - \'0\'',
      // No wider unsigned type holds a number below 0
      '(a: u8, b: u8) -> u32 => a - b',
      '(a: u8) -> u32 => -a',
      // Only the least number of a signed type has no negation in it
      '(a: i32) -> i64 => -a',
      '(a: i32, c: bool) -> i64 => -(if c { a } else { -a })',
      '(a: i32) -> i64 => -(a + 1)',
      // What is no growing operation
      '(a: u8, b: u8) -> u32 => a / b + (a ^ b)',
      '(a: u8) -> u32 => ~a',
    ]) expect([code, messages(`export func f${code}`).filter((m) => !m.startsWith('a / b'))]).toEqual([code, []])
  })
})

describe('in a generic', () => {
  test('it is said once, at the declaration, with or without an instance', () => {
    const generic = 'export func f(comptime T: int, v: T, a: u8) -> u32 => a * a\n'
    const at = generic.indexOf('a * a')
    for (const uses of ['', 'export func g(a: u8) -> u32 => f(1:i32, a) + f(1:i64, a)']) {
      const [warning, ...more] = late(generic + uses)
      expect([warning.offset, warning.notes, more]).toEqual([at, undefined, []])
      expect(apply(generic, (warning.fixes as Fix[])[0])).toContain('(a as u32) * a')
    }
  })

  test('only where every number it can be given leaves it', () => {
    const body = (code: string) => messages(`export func f(comptime n: u8, a: u8, b: u8, i: u8#n) -> u32 => ${code}\nexport func g(a: u8, b: u8) -> u32 => f(200, a, b, 3)`)
    expect(body('a * b')).toHaveLength(1)
    expect(body('a * b + n')).toHaveLength(1)
    expect(body('a * n')).toEqual([])
    expect(body('i * 2')).toEqual([])
  })
})

test('the examples and the library have none', async () => {
  const root = join(import.meta.dir, '../..')
  const found: string[] = []
  for (const folder of ['examples', 'lib']) {
    for (const file of new Glob('**/*.ents').scanSync(join(root, folder))) {
      const path = join(root, folder, file)
      const load = await loadModule(path, { includeTests: true })
      const { results } = typecheckProgram(load.modules, load.entry.path, { includeTests: true })
      for (const w of results.get(load.entry.path)?.warnings ?? []) if (w.message.includes(LATE)) found.push(`${file}: ${w.message}`)
    }
  }
  expect(found).toEqual([])
}, 60_000)
