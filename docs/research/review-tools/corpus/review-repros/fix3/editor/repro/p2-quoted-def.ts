import { server } from './harness'
const tree = process.argv[2]
const probe = (label: string, src: string, needle: string, k = 0) => {
  const s = server(src)
  let at = -1
  for (let i = 0; i <= k; i++) at = src.indexOf(needle, at + 1)
  console.log(`${tree} ${label}: hover=${JSON.stringify(s.hover(at))} def=${s.def(at)} refs=${s.refs(at)}`)
}
// the code review's case
const a = "def lf = '\\n'\nexport func f(c: u8) -> bool => c == lf || c == '\\n'\n"
probe('use of lf', a, 'lf ||')
probe('lf decl', a, 'lf =')
probe("written '\\n' in body", a, "'\\n'", 1)
// Typed def
probe('typed def', "def cr: u8 = '\\r'\nexport func f(c: u8) -> bool => c == cr\n", 'cr\n')
// Def of a def
probe('def of def', "def q = 'x'\ndef r = q\nexport func f(c: u8) -> bool => c == r\n", 'r\n')
// In a generic body
probe('generic body', "def sp = ' '\nfunc is(comptime T: type, c: T) -> bool => c == sp\nexport func f(c: u8) -> bool => is(c)\n", 'sp\n')
// In a test block
probe('test block', "def tab = '\\t'\nfunc f(c: u8) -> bool => c == 9\ntest \"t\" {\n  assert(f(tab))\n}\n", 'tab)')
// As an index and in arithmetic
probe('as index', "def one = '\\x01'\ndata buf = [1:u8, 2, 3]\nexport func f() -> u8 => buf[one]\n", 'one]')
probe('in arithmetic', "def a0 = 'a'\nexport func f(c: u8) -> u8 => c - a0\n", 'a0\n')
// Used twice on one line
probe('second use', "def q = '?'\nexport func f(c: u8) -> bool => c == q || q == c\n", 'q == c')
// Used in a template interpolation
probe('in template', "def nl = '\\n'\nfunc s(c: u8) -> []u8 => \"x\"\nexport func f() -> [][]u8 => `a${s(nl)}b`\n", 'nl)')
// A plain number def (not quoted) still works
probe('number def', "def ten = 10\nexport func f(c: u8) -> bool => c == ten\n", 'ten\n')
// A literal in the def's own body with a cast
probe('quote cast', "def big = 'z' as u32\nexport func f() -> u32 => big\n", 'big\n')
