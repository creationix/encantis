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
})
