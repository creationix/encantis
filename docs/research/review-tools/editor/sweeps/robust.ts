// Every offset of each source through hover, definition, references,
// rename and signature help, and buildMeta once; reports throws and
// positions outside the source.
import { readFileSync } from 'node:fs'
// ENC_HEAD in the environment: the encantis checkout under test
const C = `${process.env.ENC_HEAD ?? '.'}/packages/compiler`
const { parse } = await import(`${C}/parser.ts`)
const { typecheck } = await import(`${C}/checker.ts`)
const q = await import(`${C}/queries.ts`)
const { buildMeta } = await import(`${C}/meta.ts`)
let throws = 0
let outside = 0
let files = 0
for (const file of process.argv.slice(2)) {
  const source = readFileSync(file, 'utf8')
  const parsed = parse(source)
  if (!parsed.module) continue
  files++
  const check = typecheck(parsed.module, { includeTests: true, source })
  try { buildMeta(parsed.module, source, { checkResult: check }) } catch (e) { throws++; console.log(`META THROW ${file}: ${(e as Error).message}`) }
  for (let offset = 0; offset <= source.length; offset++) {
    for (const [name, f] of [['hover', q.hover], ['definition', q.gotoDefinition], ['references', q.findReferences], ['rename', q.rename], ['signature', q.signatureHelp]] as const) {
      try {
        const r = (f as any)(source, parsed.module, check, offset)
        const offs: number[] = []
        JSON.stringify(r, (k, v) => { if (k === 'offset' && typeof v === 'number') offs.push(v); return v })
        if (offs.some((o) => o < 0 || o > source.length)) { outside++; console.log(`OUTSIDE ${name} ${file}:${offset}`) }
      } catch (e) {
        throws++
        console.log(`THROW ${name} ${file}:${offset}: ${(e as Error).message.slice(0, 200)}`)
        break
      }
    }
  }
}
console.log(`${files} files, ${throws} throws, ${outside} outside`)
