import { server } from './harness'
const tree = process.argv[2]
const head = 'func take(c: u8) -> []u8 => "x"\nfunc two(a: u8, b: u8) -> []u8 => "y"\nfunc str(s: []u8) -> []u8 => s\n'
const probe = (label: string, line: string, needle: string, offsets: number[], k = 0) => {
  const src = `${head}${line}\n`
  const s = server(src)
  let at = -1
  for (let i = 0; i <= k; i++) at = src.indexOf(needle, at + 1)
  if (at < 0) { console.log(`${tree} ${label}: NEEDLE MISSING`); return }
  const out = offsets.map((o) => `${JSON.stringify(src[at + o])}->${JSON.stringify(s.hover(at + o))}`)
  console.log(`${tree} ${label}: ${out.join('  ')}`)
}
// the code review's case
probe('review quote', "export func g() -> [][]u8 => `<${take('a')}>`", "'a'", [0, 1, 2])
probe('review text <', "export func g() -> [][]u8 => `<${take('a')}>`", '<$', [0])
probe('review text >', "export func g() -> [][]u8 => `<${take('a')}>`", '>`', [0])
probe('review take', "export func g() -> [][]u8 => `<${take('a')}>`", 'take(', [0, 3], 1)
// Neighbours
probe('two interps', "export func g() -> [][]u8 => `${take('a')}-${take('b')}=`", "'b'", [0, 1, 2])
probe('two interps text', "export func g() -> [][]u8 => `${take('a')}-${take('b')}=`", '-$', [0])
probe('two interps text2', "export func g() -> [][]u8 => `${take('a')}-${take('b')}=`", '=`', [0])
probe('brace in quote', "export func g() -> [][]u8 => `<${take('}')}>`", "'}'", [0, 1, 2])
probe('brace in quote then text', "export func g() -> [][]u8 => `<${take('}')}>`", '>`', [0])
probe('backtick in quote', "export func g() -> [][]u8 => `<${take('`')}>`", "'`'", [0, 1, 2])
probe('backtick in quote then text', "export func g() -> [][]u8 => `<${take('`')}>`", '>`', [0])
probe('brace in string', "export func g() -> [][]u8 => `<${str(\"}\")}>${take('q')}`", "'q'", [0, 1, 2])
probe('backtick in string', "export func g() -> [][]u8 => `<${str(\"`\")}>${take('q')}`", "'q'", [0, 1, 2])
probe('apostrophe in text', "export func g() -> [][]u8 => `it's ${take('k')}`", "'k'", [0, 1, 2])
probe('apostrophe text piece', "export func g() -> [][]u8 => `it's ${take('k')}`", "it's", [0, 2, 3])
probe('slashes in text', "export func g() -> [][]u8 => `http://x/${take('h')}`", "'h'", [0, 1, 2])
probe('slashes in string', "export func g() -> [][]u8 => `${str(\"//\")}${take('h')}`", "'h'", [0, 1, 2])
probe('escaped backslash end', "export func g() -> [][]u8 => `a\\\\${take('e')}`", "'e'", [0, 1, 2])
probe('escape quote literal', "export func g() -> [][]u8 => `${take('\\'')}!`", "'\\''", [0, 1, 3])
probe('two args', "export func g() -> [][]u8 => `${two('m', 'n')}`", "'n'", [0, 1, 2])
probe('after template', "export func g() -> u8 => { let t = `a${take('a')}b`; 'z' }", "'z'", [0, 1, 2])
probe('comment after', "export func g() -> [][]u8 => `a${take('a')}b` // 'c'", "'c'", [1])
probe('nested template', "export func g() -> [][]u8 => `a${str(`b${take('n')}c`)}d`", "'n'", [0, 1, 2])
probe('nested template inner text', "export func g() -> [][]u8 => `a${str(`b${take('n')}c`)}d`", 'c`', [0])
probe('nested template outer text', "export func g() -> [][]u8 => `a${str(`b${take('n')}c`)}d`", 'd`', [0])
probe('plain quote', "export func g() -> u8 => 'p'", "'p'", [0, 1, 2])
probe('quote in string', "export func g() -> []u8 => \"don't\"", "don't", [0, 3])
