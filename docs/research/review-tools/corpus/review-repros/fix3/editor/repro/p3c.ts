import { server } from './harness'
const tree = process.argv[2]
const src = "func take(c: u8) -> []u8 => \"x\"\nexport func g() -> u8 {\n  let t = `a${take('a')}b`\n  let u = 'z'\n  return u\n}\n"
const s = server(src)
for (const needle of ["'a'", "'z'", 'b`']) { const at = src.indexOf(needle); console.log(tree, needle, [0, 1, 2].map((o) => JSON.stringify(s.hover(at + o))).join('  ')) }
const ml = "func take(c: u8) -> []u8 => \"x\"\nexport func g() -> [][]u8 => `first\nx ${take('m')} end`\n"
const m = server(ml)
for (const needle of ["'m'", 'end', 'x $']) { const at = ml.indexOf(needle); console.log(tree, 'multiline-noapos', needle, [0, 1, 2].map((o) => JSON.stringify(m.hover(at + o))).join('  ')) }
const one = "func take(c: u8) -> []u8 => \"x\"\nexport func g() -> [][]u8 => `it's ${take('m')} end`\n"
const n = server(one)
for (const needle of ["'m'", 'end']) { const at = one.indexOf(needle); console.log(tree, 'oneline', needle, [0, 1, 2].map((o) => JSON.stringify(n.hover(at + o))).join('  ')) }
