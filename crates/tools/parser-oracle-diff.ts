// Shows where the two results of one case of parser-oracle.ts first differ.
//
//   bun crates/tools/parser-oracle-diff.ts <case id> [out-dir]

import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const id = process.argv[2]
const out = process.argv[3] ?? join(import.meta.dir, '../../target/parser-oracle')
const ts = JSON.parse(readFileSync(join(out, 'ts', `${id}.json`), 'utf8'))
const rs = JSON.parse(readFileSync(join(out, 'rs', `${id}.json`), 'utf8'))

let shown = 0
function diff(a: any, b: any, path: string) {
  if (shown >= 8) return
  if (JSON.stringify(a) === JSON.stringify(b)) return
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const ka = Object.keys(a)
    const kb = Object.keys(b)
    if (ka.join() !== kb.join()) {
      shown++
      console.log(`${path}: keys\n  ts:   ${ka.join(' ')}\n  rust: ${kb.join(' ')}`)
      return
    }
    for (const k of ka) diff(a[k], b[k], `${path}.${k}`)
    return
  }
  shown++
  console.log(`${path}:\n  ts:   ${JSON.stringify(a)?.slice(0, 300)}\n  rust: ${JSON.stringify(b)?.slice(0, 300)}`)
}
diff(ts, rs, '')
