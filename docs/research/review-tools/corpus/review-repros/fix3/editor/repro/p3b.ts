import { server } from './harness'
const tree = process.argv[2]
const src = "func take(c: u8) -> []u8 => \"x\"\nexport func g() -> u8 {\n  let t = `a${take('a')}b`; let u = 'z'\n  return u\n}\n"
const s = server(src)
for (const needle of ["'a'", "'z'", 'b`']) { const at = src.indexOf(needle); console.log(tree, needle, [0, 1, 2].map((o) => JSON.stringify(s.hover(at + o))).join('  ')) }
// multi-line template: text on the second line
const ml = "func take(c: u8) -> []u8 => \"x\"\nexport func g() -> [][]u8 => `first\nit's ${take('m')} end`\n"
const m = server(ml)
for (const needle of ["'m'", 'end', "it's"]) { const at = ml.indexOf(needle); console.log(tree, 'multiline', needle, [0, 1, 2].map((o) => JSON.stringify(m.hover(at + o))).join('  ')) }
