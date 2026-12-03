# Run-time values given for a comptime value parameter: positions x expressions, and an oracle (((E))) in a plain let
import os, sys
out, orc = sys.argv[1], sys.argv[2]
pre = """type P = (x: u32, y: u32)
enum Sh { Ci(u32), Sq }
func ct(comptime n: u32) -> u32 => n
func Buf(comptime n: u32) -> type => (items: [n]u8)
func two(a: u32) -> u32 => a
global gv: u32 = 3
data cell = 7:u32
"""
sig = "s: P, b: bool, i: u32, t: []u32, p: *u32, xs: *[4]u32, o: ?*u32, e: Sh"
pos = {
  'body': ("export func f({S}) -> u32 {{\n  let a = ct({E})\n  return 0\n}}\n", "export func f({S}) -> u32 {{\n  let a = ((({E})))\n  return 0\n}}\n"),
  'nest': ("export func f({S}) -> u32 {{\n  let a = two(ct({E}))\n  return 0\n}}\n", "export func f({S}) -> u32 {{\n  let a = two(((({E}))))\n  return 0\n}}\n"),
  'ret': ("export func f({S}) -> u32 => ct({E})\n", "export func f({S}) -> u32 => ((({E})))\n"),
  'test': ("test \"t\" {{\n  let s = P(1, 2)\n  let b = true\n  let i: u32 = 1\n  let t: []u32 = xs\n  let p: *u32 = cell\n  let xs: *[4]u32 = [1, 2, 3, 4]\n  let o: ?*u32 = p\n  let e = Sq\n  let a = ct({E})\n}}\n", None),
  'plen': ("export func f({S}, r: *[ct({E})]u8) -> u32 => 0\n", None),
  'targ': ("export func f({S}, r: Buf({E})) -> u32 => 0\n", None),
  'gen': ("func g(comptime T: type, v: T, {S}) -> u32 {{\n  let a = ct({E})\n  return 0\n}}\nexport func f({S}) -> u32 => g(u32, 1, s, b, i, t, p, xs, o, e) + g(u8, 1, s, b, i, t, p, xs, o, e)\n", None),
}
exprs = {
  'cmp': 's < s', 'not': '!i', 'neg': '-b', 'nofield': 't.nofield', 'arity': 'two(1, 2)', 'past': 'p[3]', 'slidx': 't[i]', 'aidx': 'xs[i]',
  'unk': 'i + nope', 'boolar': 'b + 1', 'badcast': 'i as P', 'ifcond': 'if i { 1 } else { 2 }', 'match': 'match e { Ci(v) => v }',
  'deref': 'i.*', 'addr': '&i', 'arr': '[i, 1]', 'tup': '(i, 1)', 'str': '"abc"', 'len': 't.len', 'plain': 'i', 'plus': 'i + 1',
  'mix': 'xs[i] + -b', 'mix2': 't[i] + t.nofield', 'nested': 'ct(i)', 'nestneg': 'ct(-b)', 'sizeof': 'sizeof(i)', 'div0': 'i / 0', 'sx': 's.x.y',
  'opt': 'o.* + 1', 'optqq': '(o ?? p).*', 'iflet': 'if let v = o { v.* } else { 0 }', 'and': 'b && i', 'bnot': '~b', 'shift': 'i << b',
  'call': 'two(b)', 'callunk': 'nofn(i)', 'field': 's.x', 'tidx2': 't[i] + xs[i]', 'deep': 'two(two(t[i]))', 'ifidx': 'if b { t[i] } else { xs[i] }',
  'variant': 'Ci(i)', 'variant2': 'Ci(b)', 'cmpenum': 'e < e', 'gvread': 'gv + -b', 'rot': 'i <<< 1', 'flt': 'i + 1.5', 'grp': '(t[i])',
}
for pn, (tmpl, otmpl) in pos.items():
  for en, e in exprs.items():
    body = tmpl.replace('{S}', sig).replace('{E}', e).replace('{{', '{').replace('}}', '}')
    open(os.path.join(out, f'{pn}_{en}.ents'), 'w').write(pre + body)
    if otmpl:
      ob = otmpl.replace('{S}', sig).replace('{E}', e).replace('{{', '{').replace('}}', '}')
      open(os.path.join(orc, f'{pn}_{en}.ents'), 'w').write(pre + ob)
