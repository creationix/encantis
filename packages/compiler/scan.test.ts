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

// A template's text is a literal and its ${...} is code, whatever the text holds.
describe('templates', () => {
  const text = "`a // ' ${n} b` + n"
  test('the code of an interpolation, after // and a quote in the text', () => {
    expect(inCommentOrQuote(text, text.indexOf('${') + 2)).toBe(false)
  })
  test('the text', () => {
    expect(inCommentOrQuote(text, 1)).toBe(true)
    expect(inCommentOrQuote(text, text.indexOf(' b') + 1)).toBe(true)
  })
  test('code after the template', () => {
    expect(inCommentOrQuote(text, text.length - 1)).toBe(false)
  })
  test('comments and strings still count', () => {
    expect(inCommentOrQuote('a // n', 5)).toBe(true)
    expect(inCommentOrQuote('"n" + n', 1)).toBe(true)
    expect(inCommentOrQuote('"n" + n', 6)).toBe(false)
  })
})
