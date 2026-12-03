import { describe, expect, test } from 'bun:test'
import { inCommentOrQuote } from './comments'
import { nameAfter, wholeName } from './scan'

// Names have hyphens after their first letter (x-n, x--n); a hyphen run with
// no name's letter before it is minus signs.
describe('whole names', () => {
  test('a hyphen run after a letter joins a name', () => {
    const text = 'return x--n + n'
    expect(wholeName(text, text.indexOf('n', 9), 1)).toBe(false)
    expect(nameAfter(text, 'n', 0)).toBe(text.length - 1)
  })
  test('a minus, or minuses, before a name negate it', () => {
    expect(nameAfter('a + -n', 'n', 0)).toBe(5)
    expect(nameAfter('--n', 'n', 0)).toBe(2)
    expect(nameAfter('a - -n', 'n', 0)).toBe(5)
  })
  test('a hyphen after the match makes it a longer name', () => {
    expect(nameAfter('n-x + n', 'n', 0)).toBe(6)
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
