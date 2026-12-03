// nesting as the reference 2.12 states it: a block or loop 50 wherever it is, an if 46 (28 in another if's condition), a decimal float 1200, others 30
import { readFileSync } from 'node:fs'
const w = readFileSync(process.argv[2], 'utf8')
const i0 = w.indexOf('(func $f'); let d = 0, j = i0
for (; j < w.length; j++) { if (w[j] === '(') d++; else if (w[j] === ')') { d--; if (d === 0) break } }
const wat = w.slice(i0, j + 1)
const open: { weight: number; condition: boolean }[] = []
let depth = 0, max = 0
for (let i = 0; i < wat.length; i++) {
  const c = wat[i]
  if (c === '(') {
    const word = /^[\w.]*/.exec(wat.slice(i + 1, i + 24))?.[0] ?? ''
    const parent = open[open.length - 1]
    if (parent && (word === 'then' || word === 'else')) parent.condition = false
    const inCondition = parent?.condition === true
    let weight = word === 'block' || word === 'loop' ? 50 : word === 'if' ? (inCondition ? 28 : 46) : /^(?:func|then|else|result|param|local|type)$/.test(word) ? 0 : 30
    open.push({ weight, condition: word === 'if' }); depth += weight; if (depth > max) max = depth
  } else if (c === ')') depth -= open.pop()?.weight ?? 0
}
console.log(max)
