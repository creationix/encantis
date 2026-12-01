// bun nest.ts file.wat : nestingOf (HEAD's packages/compiler/codegen.ts) of the function $f
import { resolve } from 'node:path'
const { nestingOf } = await import(resolve(process.env.HEAD ?? '.', 'packages/compiler/codegen.ts'))
import { readFileSync } from 'node:fs'
const wat = readFileSync(process.argv[2], 'utf8')
const i = wat.indexOf('(func $f')
let d = 0, j = i
for (; j < wat.length; j++) { if (wat[j] === '(') d++; else if (wat[j] === ')') { d--; if (d === 0) break } }
console.log(nestingOf(wat.slice(i, j + 1)))
