// bun deepest.ts file.wat : for each func past MIN, its weighted nesting (head's rules) and the path to the deepest point
import { readFileSync } from 'node:fs'
const wat = readFileSync(process.argv[2], 'utf8')
function walk(w: string) {
  const open: { weight: number; condition: boolean; word: string }[] = []
  let depth = 0, max = 0, best: string[] = []
  for (let i = 0; i < w.length; i++) {
    const c = w[i]
    if (c === ';' && w[i + 1] === ';') { while (i < w.length && w[i] !== '\n') i++ }
    else if (c === '(') {
      const word = /^[\w.]*/.exec(w.slice(i + 1, i + 24))?.[0] ?? ''
      const parent = open[open.length - 1]
      if (parent && (word === 'then' || word === 'else')) parent.condition = false
      const inCondition = parent?.condition === true && !/^(?:result|param|type)$/.test(word)
      let weight = word === 'block' || word === 'loop' ? 50 : word === 'if' ? 46 : /^(?:func|then|else|result|param|local|type)$/.test(word) ? 0 : 30
      if (inCondition && weight > 30) weight = word === 'if' ? 28 : 30
      let label = inCondition ? word + '?' : word
      if ((word === 'f32.const' || word === 'f64.const')) { const t = /^\s*([^\s()]*)/.exec(w.slice(i + 1 + word.length, i + 80))?.[1] ?? ''; if (!/^[+-]?(?:nan|inf|0x)/.test(t)) { weight = 1200; label = word + ':' + t } }
      open.push({ weight, condition: word === 'if', word: label })
      depth += weight
      if (depth > max) { max = depth; best = open.map((o) => o.word) }
    } else if (c === ')') depth -= open.pop()?.weight ?? 0
  }
  return { max, best }
}
let i = 0
while ((i = wat.indexOf('(func ', i)) >= 0) {
  let d = 0, j = i
  for (; j < wat.length; j++) { if (wat[j] === '(') d++; else if (wat[j] === ')') { d--; if (d === 0) break } }
  const { max, best } = walk(wat.slice(i, j + 1))
  if (max > Number(process.env.MIN ?? 6000)) {
    const counts: string[] = []
    let prev = '', c = 0
    for (const w of best.filter((w) => w !== 'then' && w !== 'else')) { if (w === prev) c++; else { if (prev) counts.push(c > 1 ? `${prev}x${c}` : prev); prev = w; c = 1 } }
    counts.push(c > 1 ? `${prev}x${c}` : prev)
    console.log(wat.slice(i, i + 30).split(' ')[1], 'nesting', max, 'path:', counts.join(' '))
  }
  i = j
}
