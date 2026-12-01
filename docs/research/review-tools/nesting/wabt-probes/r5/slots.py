import struct, json
NV=72
shapes=[None,'(a: f32)','(f64)','(a: f32, b: f64)','(u64, f32)','(i8, u16, u32)','(u128)','(bool, f64)','(x: i16, y: f32, z: u8)']
def sh(k): return shapes[k % len(shapes)]
decl='enum E { ' + ', '.join(f'V{k}{sh(k) or ""}' for k in range(NV)) + ' }'
def mkval(k):
    s=sh(k)
    if s is None: return f'V{k}'
    return {
     '(a: f32)': f'V{k}((n % 1000) as f32 + 0.5)',
     '(f64)': f'V{k}((n as f64) * 0.25)',
     '(a: f32, b: f64)': f'V{k}((n % 77) as f32, (n as f64) + 0.125)',
     '(u64, f32)': f'V{k}((n as u64) * 1000000007, (n % 50) as f32)',
     '(i8, u16, u32)': f'V{k}(((n % 200) as i32 - 100) as i8, (n % 60000) as u16, n * 3)',
     '(u128)': f'V{k}((n as u128) << 70)',
     '(bool, f64)': f'V{k}(n % 2 == 1, (n as f64) / 8.0)',
     '(x: i16, y: f32, z: u8)': f'V{k}(((n % 3000) as i32 - 1500) as i16, (n % 33) as f32 + 0.75, (n % 256) as u8)',
    }[s]
def pat_hash(k):
    s=sh(k)
    if s is None: return f'V{k} => {k}'
    return {
     '(a: f32)': f'V{k}(a) => (a * 2.0) as u32 + {k}',
     '(f64)': f'V{k}(p) => (p * 4.0) as u32 + {k}',
     '(a: f32, b: f64)': f'V{k}(a, b) => a as u32 * 7 + (b * 8.0) as u32 + {k}',
     '(u64, f32)': f'V{k}(p, q) => ((p >> 3) as u32) + q as u32 + {k}',
     '(i8, u16, u32)': f'V{k}(p, q, r) => ((p as i32) + 1000) as u32 + q as u32 * 3 + r + {k}',
     '(u128)': f'V{k}(p) => ((p >> 70) as u32) * 5 + {k}',
     '(bool, f64)': f'V{k}(p, q) => (if p {{ 11 }} else {{ 22 }}) + (q * 8.0) as u32 + {k}',
     '(x: i16, y: f32, z: u8)': f'V{k}(x, y, z) => ((x as i32) + 5000) as u32 + (y * 4.0) as u32 + z as u32 + {k}',
    }[s]
L=['export memory', decl, 'data cells = mut [V0, V0, V0, V0]']
L.append(f'func mk(n: u32) -> E => match n % {NV} {{\n' + '\n'.join(f'  {k} => {mkval(k)}' for k in range(NV)) + '\n  _ => V0\n}')
L.append('func hash(e: E) -> u32 => match e {\n' + '\n'.join('  ' + pat_hash(k) for k in range(NV)) + '\n}')
L.append('export func direct(n: u32) -> u32 => hash(mk(n))')
L.append('export func viamem(n: u32, slot: u32) -> u32 {\n  let s = slot & 3\n  cells[s] = mk(n)\n  cells[(s + 1) & 3] = mk(n + 1)\n  return hash(cells[s])\n}')
open('slots.ents','w').write('\n'.join(L)+'\n')
def f32(x): return struct.unpack('f', struct.pack('f', x))[0]
def trunc(x): return int(x) & 0xffffffff
M=0xffffffff
def model(n):
    k=n%NV; s=sh(k)
    if s is None: return k
    if s=='(a: f32)': a=f32((n%1000)+0.5); return (trunc(f32(a*2.0))+k)&M
    if s=='(f64)': p=n*0.25; return (trunc(p*4.0)+k)&M
    if s=='(a: f32, b: f64)': a=f32(n%77); b=n+0.125; return (trunc(a)*7+trunc(b*8.0)+k)&M
    if s=='(u64, f32)': p=(n*1000000007)&0xffffffffffffffff; q=f32(n%50); return (((p>>3)&M)+trunc(q)+k)&M
    if s=='(i8, u16, u32)':
        p=((n%200)-100); p=((p+128)&255)-128; q=(n%60000)&0xffff; r=(n*3)&M
        return ((p+1000)+q*3+r+k)&M
    if s=='(u128)': p=(n<<70)&((1<<128)-1); return (((p>>70)&M)*5+k)&M
    if s=='(bool, f64)': p=(n%2==1); q=n/8.0; return ((11 if p else 22)+trunc(q*8.0)+k)&M
    if s=='(x: i16, y: f32, z: u8)':
        x=((n%3000)-1500); y=f32((n%33)+0.75); z=n%256
        return ((x+5000)+trunc(f32(y*4.0))+z+k)&M
ns=list(range(0,400))+[100000+i*13 for i in range(100)]
json.dump([[n, model(n)] for n in ns], open('slots.json','w'))
