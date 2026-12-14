import { describe, expect, test } from 'bun:test'
import { inCommentOrQuote } from './comments'
import { nameAfter, wholeName } from './scan'

// A name is letters, digits and underscores; a - is always an operator.
describe('whole names', () => {
  test('an underscore joins a name', () => {
    const text = 'return x_n + n'
    expect(wholeName(text, text.indexOf('n', 8), 1)).toBe(false)
    expect(nameAfter(text, 'n', 0)).toBe(text.length - 1)
  })
  test('a minus before or after a name is no part of it', () => {
    expect(nameAfter('x-n', 'n', 0)).toBe(2)
    expect(nameAfter('n-x', 'n', 0)).toBe(0)
    expect(nameAfter('a + -n', 'n', 0)).toBe(5)
    expect(nameAfter('x--n', 'n', 0)).toBe(3)
  })
})

// What is in a comment or a quoted string is no code.
describe('comments and quotes', () => {
  test('comments and strings count', () => {
    expect(inCommentOrQuote('a // n', 5)).toBe(true)
    expect(inCommentOrQuote('"n" + n', 1)).toBe(true)
    expect(inCommentOrQuote('"n" + n', 6)).toBe(false)
  })
  test('a name in a comment or a string after a declaration is passed over', () => {
    expect(nameAfter('func f() // n\n "n" + n', 'n', 0)).toBe(21)
    expect(nameAfter('n /* n */', 'n', 1)).toBe(-1)
  })
  test('a name found ends the reading: an outline of a long file is quick', () => {
    const text = Array.from({ length: 20000 }, (_, i) => `func f${i}(x: u32) -> u32 => x`).join('\n')
    const start = performance.now()
    for (let i = 0; i < 20000; i += 7) expect(nameAfter(text, `f${i}`, text.indexOf(`func f${i}(`))).toBe(text.indexOf(`func f${i}(`) + 5)
    expect(performance.now() - start).toBeLessThan(1000)
  })
})
