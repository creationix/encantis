# Left-out variant probes: each position x expression, and an oracle with the variants as numbers
import os, sys
out, orc = sys.argv[1], sys.argv[2]
pre = """func idf(comptime n: u32) -> u32 => n
func Buf(comptime n: u32) -> type => (items: [n]u8)
func two() -> u32 => 2
def k = 4
def dk: u32 = -true
data arr = [1:u8, 2]
global gv: u32 = 3
enum Color { Red, Green }
"""
clash = "enum Q { A }\nenum Q { B, C }\n"
pos = {
  'glen': ('global g: [{E}]u8\n', 'gv'),
  'tfield': ('type T = (a: [{E}]u8)\n', 'gv'),
  'plen': ('export func f(x: u32, p: *[{E}]u8) -> u32 => 0\n', 'x'),
  'rep': ('export func f(x: u32) -> u32 {{\n  let a = [0:u8; {E}]\n  return 0\n}}\n', 'x'),
  'drep': ('data d = [0:u8; {E}]\n', 'gv'),
  'dlen': ('data d: *mut [{E}]u8 = mut [0, 0, 0]\n', 'gv'),
  'carg': ('export func f(x: u32) -> u32 => idf({E})\n', 'x'),
  'targ': ('export func f(x: u32, r: Buf({E})) -> u32 => 0\n', 'x'),
  'def': ('def kk = {E}\nexport func f(x: u32) -> u32 => kk\n', 'gv'),
  'tdef': ('def kk: u32 = {E}\nexport func f(x: u32) -> u32 => kk\n', 'gv'),
  'rng': ('export func f(x: u32, i: u32#({E})) -> u32 => i\n', 'x'),
  'szof': ('export func f(x: u32) -> u32 => sizeof([{E}]u8)\n', 'x'),
}
exprs = {
  'b': 'B', 'b1': 'B + 1', 'bsz': 'B * 2 + sizeof(u64)', 'bzz': 'B + zz', 'zzb': 'zz + B', 'brt': 'B + {R}', 'rtb': '{R} + B',
  'bnof': 'B + nofunc()', 'btwo': 'B + two()', 'bneg': 'B + -true', 'negb': '-true + B', 'bc': 'B + C', 'bczz': 'B + C + zz',
  'bdiv0': 'B / 0', 'b1div0': 'B + 1 / 0', 'bred': 'B + Red', 'btrue': 'B + true', 'bflt': 'B + 1.5', 'grp': '(B)',
  'cast': 'B as u32', 'neg': '-B', 'not': '~B', 'shl': 'B << 2', 'bk': 'B + k', 'bdk': 'B + dk', 'bgv': 'B + gv', 'blen': 'B + arr.len',
  'bcp': "B + 'a'", 'bb': 'B + B', 'cmp': 'B == 1', 'ifx': 'if {R} > 1 {{ B }} else {{ 3 }}', 'bif': 'B + (if true { 1 } else { 2 })',
  'bcall': 'B(1)', 'bidx': 'arr[B]', 'bmod0': 'B % 0', 'divb': '6 / (B - 1)', 'bzzneg': 'B + zz + -true', 'bty': 'B + u32', 'bbig': 'B + 4294967296',
  'bfn': 'B + idf(2)', 'bfnrt': 'B + idf({R})', 'brot': 'B <<< 1', 'band': 'B && true',
}
for pn, (tmpl, rt) in pos.items():
  for en, e in exprs.items():
    ee = e.replace('{R}', rt).replace('{{', '{').replace('}}', '}')
    body = tmpl.replace('{E}', ee).replace('{{', '{').replace('}}', '}')
    open(os.path.join(out, f'{pn}_{en}.ents'), 'w').write(pre + clash + body)
    import re
    oe = re.sub(r'\bB\b', '1', re.sub(r'\bC\b', '2', ee))
    obody = tmpl.replace('{E}', oe).replace('{{', '{').replace('}}', '}')
    open(os.path.join(orc, f'{pn}_{en}.ents'), 'w').write(pre + "enum Q { A }\n\n" + obody)
