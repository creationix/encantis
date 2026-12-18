// Syntax highlighting for the site's code: Encantis (language-ents, language-encantis)
// and WAT (language-wat). It colours the tokens of the text already in each block,
// so a page without JavaScript shows the same code, uncoloured.

const KEYWORDS = new Set(('if elif else while for in loop do match break continue return when defer func let set global ' +
  'data def type enum extern import export memory inline mut as to asbits within true false int float sizeof comptime test assert host').split(' '))
const TYPES = /^(?:[ui](?:8|16|32|64|128|256|512)|f32|f64|bool)$/

// One alternative per kind of token, in the order they are tried.
const ENTS = new RegExp([
  String.raw`(\/\/[^\n]*|\/\*[\s\S]*?\*\/)`, // 1 comment
  String.raw`("(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|` + '`' + String.raw`(?:[^` + '`' + String.raw`\\]|\\.)*` + '`' + ')', // 2 string, template
  String.raw`(\b(?:0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+|\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?)\b)`, // 3 number
  String.raw`([A-Za-z_][A-Za-z0-9_]*)(?=\s*\()`, // 4 a name that is called or declared
  String.raw`([A-Za-z_][A-Za-z0-9_]*)`, // 5 any other word
].join('|'), 'g')

const WAT = new RegExp([
  String.raw`(;;[^\n]*|\(;[\s\S]*?;\))`, // 1 comment
  String.raw`("(?:[^"\\]|\\.)*")`, // 2 string
  String.raw`(\b-?(?:0x[0-9a-fA-F]+|\d+(?:\.\d+)?)\b)`, // 3 number
  String.raw`(\$[\w.$-]+)`, // 4 a $name
  String.raw`((?<=\()[a-z][\w.]*)`, // 5 the instruction or form after a parenthesis
].join('|'), 'g')

const escapeHtml = (text) => text.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c])
const span = (cls, text) => `<span class="${cls}">${escapeHtml(text)}</span>`

function ents(source) {
  let html = ''
  let at = 0
  for (const m of source.matchAll(ENTS)) {
    html += escapeHtml(source.slice(at, m.index))
    at = m.index + m[0].length
    const [word, comment, string, number, called, other] = m
    if (comment) html += span('c', comment)
    else if (string) html += span('s', string)
    else if (number) html += span('n', number)
    else {
      const name = called ?? other
      if (KEYWORDS.has(name)) html += span('k', name)
      else if (TYPES.test(name) || /^[A-Z]/.test(name)) html += span('t', name)
      else if (called) html += span('f', name)
      else html += escapeHtml(word)
    }
  }
  return html + escapeHtml(source.slice(at))
}

function wat(source) {
  let html = ''
  let at = 0
  for (const m of source.matchAll(WAT)) {
    html += escapeHtml(source.slice(at, m.index))
    at = m.index + m[0].length
    const [, comment, string, number, name, op] = m
    if (comment) html += span('c', comment)
    else if (string) html += span('s', string)
    else if (number) html += span('n', number)
    else if (name) html += span('f', name)
    else html += span(/^(?:module|func|param|result|local|export|import|memory|data|global|type|block|loop|if|then|else)$/.test(op) ? 'k' : 't', op)
  }
  return html + escapeHtml(source.slice(at))
}

export function highlight(root = document) {
  for (const code of root.querySelectorAll('code.language-ents, code.language-encantis, code.ents')) {
    code.innerHTML = ents(code.textContent)
  }
  for (const code of root.querySelectorAll('code.language-wat, code.wat')) {
    code.innerHTML = wat(code.textContent)
  }
}

highlight()
