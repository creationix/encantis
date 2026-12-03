import { server } from './harness'
const tree = process.argv[2]
const src = "def n = 1 + 2\nexport func f() -> i32 => n\n"
const s = server(src); const at = src.lastIndexOf('n\n')
console.log(`${tree} def n = 1 + 2: hover=${JSON.stringify(s.hover(at))} def=${s.def(at)} refs=${s.refs(at)}`)
