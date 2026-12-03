# Refused test functions and imports (keepOwn / refusedOwn), and uses of the name
# usage: python3 genref.py [outdir]   (default: ref)
import os, sys, itertools
OUT = sys.argv[1] if len(sys.argv) > 1 else 'ref'
os.makedirs(OUT, exist_ok=True)
open(f'{OUT}/lib.ents', 'w').write('export func f1() -> u32 => 11\nexport func f2(x: u64) -> u64 => x + 12\nexport func f3() -> u32 => 13\nexport global lg: u32 = 5\n')
APPLY = 'func apply(comptime k: () -> u32) -> u32 => k()\n'
MOD = {
  'imp': 'import "env" "f" func f() -> u32\n',
  'imps': 'import "./lib" "f1" func f() -> u32\n',
  'gen': 'func f(comptime T: type, x: T) -> u32 => 1\n',
  'glob': 'global f: u32 = 7\n',
  'shr': 'func f() -> u32 => 1\nfunc f(x: u32) -> u32 => x\n',
  'def': 'def f = 3\n',
  'data': 'data f = [1:u8]\n',
  'mod2': 'func f() -> u32 => 1\n',  # a module function: the test's first takes it, the second is refused
  'none': '',
}
# what the module's f is used as in module code (so the module's own is used)
MUSE = {
  'imp': 'f()', 'imps': 'f()', 'gen': 'f(1)', 'glob': 'f', 'shr': 'f() + f(1)', 'def': 'f', 'data': '0', 'mod2': 'f()', 'none': '0',
}
DECL = {
  'fs': ['func f() -> u32 => 9'],
  'fd': ['func f(x: u64) -> u64 => x + 1'],
  'fi': ['inline func f() -> u32 => 9'],
  'hs': ['import "env" "hf" func f() -> u32'],
  'hd': ['import "env" "hf" func f(x: u64) -> u64'],
  'ss': ['import "./lib" "f3" func f() -> u32'],
  'sd': ['import "./lib" "f2" func f(x: u64) -> u64'],
  'gl': ['import "env" "hg" global f: u32'],
  'g2': ['import "env" (', '  "a" func f(x: u64) -> u64', '  "b" func f() -> u32', ')'],
  'g3': ['import "env" (', '  "a" func f(x: u64) -> u64', '  "b" global f: u32', '  "c" func f() -> u32', ')'],
}
USE = {
  'none': [],
  'call0': ['assert f() > 0'],
  'call1': ['assert f(1:u64) > 0'],
  'above': None,  # call above the declaration
  'apply': ['assert apply(f) > 0'],
  'meth': ['let x: u64 = 1', 'assert x.f() > 0'],
  'later': None,  # a later test calls f()
  'nested': None,  # a group: nested test after the declaration calls
}
def ind(lines, n): return [(' ' * n + l) if l else l for l in lines]
count = 0
for m, d, u in itertools.product(MOD, DECL, USE):
  first = ['func f() -> u32 => 1'] if m in ('mod2', 'none') else []
  decl = first + DECL[d]
  head = APPLY + MOD[m] + f'export func mu() -> u32 => {MUSE[m]}\n\n'
  if u == 'above':
    body = ['assert f() > 0'] + decl
    src = head + 'test "t" {\n' + '\n'.join(ind(body, 2)) + '\n}\n'
  elif u == 'later':
    src = head + 'test "t" {\n' + '\n'.join(ind(decl + ['assert 1 == 1'], 2)) + '\n}\n\ntest "later" {\n  assert f() > 0\n}\n'
  elif u == 'nested':
    src = head + 'test "g" {\n' + '\n'.join(ind(decl, 2)) + '\n  test "n" {\n    assert f() > 0\n  }\n}\n'
  else:
    body = decl + USE[u] + (['assert 1 == 1'] if not USE[u] else [])
    src = head + 'test "t" {\n' + '\n'.join(ind(body, 2)) + '\n}\n'
  open(f'{OUT}/r-{m}-{d}-{u}.ents', 'w').write(src); count += 1
print(count)
