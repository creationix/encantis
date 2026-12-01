import { server } from './harness'
const tree = process.argv[2]
const src = "def k = 5\ndef h = 0.5\nexport func f() -> i32 => -k + k\nexport func g() -> f64 => -h\n"
const s = server(src)
for (const [label, at] of [['-k', src.indexOf('-k') + 1], ['+ k', src.indexOf('+ k') + 2], ['-h', src.indexOf('-h') + 1], ['decl k', 4]] as [string, number][]) console.log(label, JSON.stringify(s.hover(at)), s.def(at), s.refs(at))
