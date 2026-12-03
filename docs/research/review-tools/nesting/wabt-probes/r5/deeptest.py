import sys
N=int(sys.argv[1]); out=sys.argv[2]
L=['enum E { A, B(x: u32), C(y: u32, z: u32) }','global acc: u32 = 0','func mk(n: u32) -> E => match n % 3 { 0 => A, 1 => B(n), _ => C(n, n + 1) }','']
body=[]
ind='  '
for i in range(N):
    body.append(ind + f'for i{i} in 2 {{')
    ind += '  '
    body.append(ind + f'let v{i} = i{i} + {i}')
    body.append(ind + f'let e{i} = mk(v{i})')
    body.append(ind + f'match e{i} {{')
    body.append(ind + f'  B(x{i}) => {{ acc = acc + x{i} }}')
    body.append(ind + f'  C(y{i}, z{i}) => {{ acc = acc * 3 + y{i} + z{i} }}')
    body.append(ind + '  _ => { acc = acc + 1 }')
    body.append(ind + '}')
    body.append(ind + f'break when i{i} == 1')
for i in range(N):
    ind = ind[:-2]
    body.append(ind + '}')
acc=0
def rec(i):
    global acc
    if i==N: return
    for it in range(2):
        v=it+i; t=v%3
        if t==1: acc=(acc+v)&0xffffffff
        elif t==2: acc=(acc*3+v+v+1)&0xffffffff
        else: acc=(acc+1)&0xffffffff
        if it==1: break
        rec(i+1)
rec(0)
L.append('export func run() -> u32 {\n  acc = 0\n' + '\n'.join(body) + '\n  return acc\n}')
L.append('test "deep test" {\n  acc = 0\n' + '\n'.join(body) + f'\n  assert acc == {acc}\n}}')
L.append(f'test "run" {{\n  assert run() == {acc}\n}}')
open(out,'w').write('\n'.join(L)+'\n')
print('want', acc)
