// check one module on its own, as the editor does when imports are unread
// ENCANTIS in the environment: the encantis checkout to use
const { parse } = await import(`${process.env.ENCANTIS ?? '.'}/packages/compiler/parser`)
const { typecheck } = await import(`${process.env.ENCANTIS ?? '.'}/packages/compiler/checker`)
import { readFileSync } from 'node:fs'
const src = readFileSync(process.argv[2], 'utf8')
const p = parse(src)
if (p.errors?.length) { console.log('parse:', p.errors.map((e: any) => e.message)); process.exit(0) }
const r = typecheck(p.module!)
for (const e of r.errors) console.log(`error @${e.offset}: ${e.message}`)
for (const w of (r as any).warnings ?? []) console.log(`warning @${w.offset}: ${w.message}`)
console.log('done')
