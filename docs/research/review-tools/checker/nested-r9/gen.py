# Generates probes: a test takes the name f over, f is then reused somewhere.
# usage: python3 gen.py [outdir]   (default: gen)
import os, sys, itertools
OUT = sys.argv[1] if len(sys.argv) > 1 else 'gen'
os.makedirs(OUT, exist_ok=True)
open(f'{OUT}/lib.ents', 'w').write('export func f1() -> u32 => 11\nexport func f2() -> u32 => 12\nexport func f3() -> u32 => 13\nexport global lg: u32 = 5\n')

MODULE = {
  'mf': 'func f() -> u32 => 1\n',
  'mn': '',
}
H = lambda n: f'"{n}" func f() -> u32'
S = lambda n: f'"f{n}" func f() -> u32'
G = lambda n: f'"g{n}" global f: u32'
TAKE = {
  'tf': ['func f() -> u32 => 2'],
  'th': ['import "env" "h1" func f() -> u32'],
  'ts': ['import "./lib" "f1" func f() -> u32'],
  'tg': ['import "env" "g1" global f: u32'],
  'tsg': ['import "./lib" "lg" global f: u32'],
}
def grp(src, items):
  return [f'import "{src}" ('] + [f'  {i}' for i in items] + [')']
TAKE['g2hh'] = grp('env', [H('h1'), H('h2')])
TAKE['g2hg'] = grp('env', [H('h1'), G(1)])
TAKE['g2gh'] = grp('env', [G(1), H('h1')])
TAKE['g2gg'] = grp('env', [G(1), G(2)])
TAKE['g2ss'] = grp('./lib', [S(1), S(2)])
TAKE['g2sg'] = grp('./lib', [S(1), '"lg" global f: u32'])
TAKE['g3hhh'] = grp('env', [H('h1'), H('h2'), H('h3')])
TAKE['g3hgh'] = grp('env', [H('h1'), G(1), H('h2')])
TAKE['g3ghg'] = grp('env', [G(1), H('h1'), G(2)])
TAKE['g3sss'] = grp('./lib', [S(1), S(2), S(3)])
TAKE['g2hhp'] = grp('env', ['"h1" func f() -> u32', '"h2" func f(x: u32) -> u32'])
TAKE['g2ho'] = grp('env', ['"h1" func f() -> u32', '"q" func q() -> u32'])  # one item f, one other

# reuse in a body (module function or test statements)
BODY = {
  'let': ['let f: u32 = 3'],
  'for': ['for f in 3 { }'],
  'iflet': ['let o: ?*u32 = 0', 'if let f = o { }'],
  'match': ['let r: u32 = match 3 { f => 1, _ => 0 }'],
  'nest': ['func f() -> u32 => 5'],
  'nestc': ['let c: u32 = 1', 'func f() -> u32 => c'],
}
# reuse at a declaration level (module or test)
DECL = {
  'func': ['func f() -> u32 => 4'],
  'funcp': ['func f(x: u32) -> u32 => x'],
  'imph': ['import "env" "z" func f() -> u32'],
  'imps': ['import "./lib" "f2" func f() -> u32'],
  'impg': ['import "env" "zg" global f: u32'],
  'def': ['def f = 7'],
  'data': ['data f = [1:u8]'],
}
MODDECL = dict(DECL, glob=['global f: u32 = 0'])

def use_of(take):
  return 'assert f == 0' if 'global' in TAKE[take][-1] and 'func' not in ' '.join(TAKE[take][-2:]) else 'assert f() > 0'

def ind(lines, n):
  return [(' ' * n + l) if l else l for l in lines]

def write(name, text):
  open(f'{OUT}/{name}.ents', 'w').write(text)

count = 0
for m, take in itertools.product(MODULE, TAKE):
  takelines = TAKE[take]
  # where: below (module code below the test)
  for k, body in BODY.items():
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n}\n\nexport func g() -> u32 {\n' + '\n'.join(ind(body, 2)) + '\n  return 0\n}\n'
    write(f'below-{m}-{take}-{k}', src); count += 1
    # later test
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n}\n\ntest "later" {\n' + '\n'.join(ind(body, 2)) + '\n  assert 1 == 1\n}\n'
    write(f'later-{m}-{take}-{k}', src); count += 1
    # same test
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n' + '\n'.join(ind(body, 2)) + '\n}\n'
    write(f'same-{m}-{take}-{k}', src); count += 1
    # group: take in group, reuse in nested test after
    src = MODULE[m] + '\ntest "grp" {\n' + '\n'.join(ind(takelines, 2)) + '\n  test "inner" {\n' + '\n'.join(ind(body, 4)) + '\n    assert 1 == 1\n  }\n}\n'
    write(f'grpin-{m}-{take}-{k}', src); count += 1
    # nested: take in nested test, reuse in a sibling nested test, then module code after the group
    src = MODULE[m] + '\ntest "grp" {\n  test "a" {\n' + '\n'.join(ind(takelines, 4)) + '\n  }\n  test "b" {\n' + '\n'.join(ind(body, 4)) + '\n    assert 1 == 1\n  }\n}\n\nexport func g() -> u32 {\n' + '\n'.join(ind(body, 2)) + '\n  return 0\n}\n'
    write(f'sib-{m}-{take}-{k}', src); count += 1
  for k, decl in DECL.items():
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n}\n\ntest "later" {\n' + '\n'.join(ind(decl, 2)) + '\n  assert 1 == 1\n}\n'
    write(f'laterd-{m}-{take}-{k}', src); count += 1
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n' + '\n'.join(ind(decl, 2)) + '\n}\n'
    write(f'samed-{m}-{take}-{k}', src); count += 1
    src = MODULE[m] + '\ntest "grp" {\n' + '\n'.join(ind(takelines, 2)) + '\n  test "inner" {\n' + '\n'.join(ind(decl, 4)) + '\n    assert 1 == 1\n  }\n}\n'
    write(f'grpind-{m}-{take}-{k}', src); count += 1
    src = MODULE[m] + '\ntest "grp" {\n  test "a" {\n' + '\n'.join(ind(takelines, 4)) + '\n  }\n  test "b" {\n' + '\n'.join(ind(decl, 4)) + '\n    assert 1 == 1\n  }\n}\n'
    write(f'sibd-{m}-{take}-{k}', src); count += 1
  for k, decl in MODDECL.items():
    src = MODULE[m] + '\ntest "take" {\n' + '\n'.join(ind(takelines, 2)) + '\n}\n\n' + '\n'.join(decl) + '\n'
    write(f'belowd-{m}-{take}-{k}', src); count += 1
print(count)
