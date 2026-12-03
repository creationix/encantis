import { pat } from './pats.mjs'
import { writeFileSync } from 'node:fs'
const [name, n, t, out] = process.argv.slice(2)
writeFileSync(out, pat(name, +n, t))
