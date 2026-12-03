import { readFileSync } from 'node:fs'
const m = new WebAssembly.Module(readFileSync(process.argv[2]))
const i = new WebAssembly.Instance(m, { env: { 'apply<inc>': (x) => { console.log('host apply<inc> called with', x); return 999 } } })
console.log('m() =', i.exports.m(), '(expected 6)')
