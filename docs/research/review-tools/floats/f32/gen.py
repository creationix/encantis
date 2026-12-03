# gen.py seed count kind : writes m<seed>.ents and m<seed>.json
import sys, random, json, struct
from fractions import Fraction as F
from decimal import Decimal, getcontext
getcontext().prec = 400

def f32_round(q):
    """correctly rounded f32 (ties to even) of a Fraction, as bits"""
    sign = 0
    if q < 0: sign = 1; q = -q
    if q == 0: return sign << 31
    # find e with 2^e <= q < 2^(e+1)
    e = q.numerator.bit_length() - q.denominator.bit_length()
    if F(2) ** e > q: e -= 1
    if F(2) ** (e + 1) <= q: e += 1
    E = max(e, -126)          # exponent of the grid
    ulp = F(2) ** (E - 23)
    m = q / ulp               # mantissa in units of ulp
    fl = m.numerator // m.denominator
    rem = m - fl
    if rem > F(1, 2) or (rem == F(1, 2) and fl % 2 == 1): fl += 1
    # fl * 2^(E-23)
    if fl == 0: return sign << 31
    if fl >= 2 ** 24: fl //= 2; E += 1   # carried
    if E > 127: return (sign << 31) | 0x7f800000
    if fl < 2 ** 23:  # subnormal
        assert E == -126
        return (sign << 31) | fl
    return (sign << 31) | ((E + 127) << 23) | (fl - 2 ** 23)

def f64_of(text): return struct.unpack('<Q', struct.pack('<d', float(text)))[0]
def bits_f(b): return struct.unpack('<f', struct.pack('<I', b))[0]
def exact_decimal(q):
    # q is a dyadic rational: write it exactly as a decimal digits.digits
    s = format(Decimal(q.numerator) / Decimal(q.denominator), 'f')
    if '.' not in s: s += '.0'
    return s

def f32_value(bits):  # Fraction of f32 bits (finite)
    s = -1 if bits >> 31 else 1
    e = (bits >> 23) & 0xff; m = bits & 0x7fffff
    if e == 0: return s * F(m) * F(2) ** -149
    return s * F(m + 2 ** 23) * F(2) ** (e - 150)

def lit_text(q, digits=None):
    """a floatLiteral text for Fraction q (positive), exact or rounded to `digits` significant digits"""
    d = Decimal(q.numerator) / Decimal(q.denominator)
    if digits is not None:
        d = +Decimal(format(d, f'.{digits - 1}e'))
    s = format(d, 'e')  # d.ddddE+x
    mant, ex = s.split('e')
    if '.' not in mant: mant += '.0'
    return f"{mant}e{int(ex)}"

def to_fraction(text):
    t = text.lower()
    neg = t.startswith('-')
    if neg: t = t[1:]
    if 'e' in t: m, e = t.split('e'); e = int(e)
    else: m, e = t, 0
    a, b = m.split('.')
    q = F(int(a + b)) * F(10) ** (e - len(b))
    return -q if neg else q

def gen_texts(rnd, count):
    out = []
    while len(out) < count:
        k = rnd.random()
        if k < 0.25:
            # random decimal
            nd = rnd.randint(1, 25)
            digs = str(rnd.randint(1, 9)) + ''.join(str(rnd.randint(0, 9)) for _ in range(nd - 1))
            e = rnd.randint(-50, 40)
            t = f"{digs[0]}.{digs[1:] or '0'}e{e}"
        else:
            # around a midpoint of two f32s
            region = rnd.random()
            if region < 0.15: bits = rnd.randint(0, 0x7fffff)          # subnormal
            elif region < 0.25: bits = rnd.choice([0x7f7fffff, 0x7f7ffffe, 0x00800000, 0x007fffff, 0x00000000, 0x00000001, 0x3f800000, 0x3f7fffff])
            else: bits = rnd.randint(0x00800000, 0x7f7ffffe)
            lo = f32_value(bits)
            hi = f32_value(bits + 1) if bits != 0x7f7fffff else F(2) ** 128
            mid = (lo + hi) / 2
            how = rnd.random()
            if how < 0.25: t = lit_text(mid)                                  # exactly halfway
            elif how < 0.5: t = lit_text(mid, 17)                             # its shortest-ish f64 text
            elif how < 0.75:
                eps = (hi - lo) * F(1, 10 ** rnd.randint(3, 30))
                t = lit_text(mid + rnd.choice([-1, 1]) * eps, rnd.randint(20, 60))
            else: t = lit_text(mid, rnd.randint(9, 25))
        if rnd.random() < 0.3: t = '-' + t
        # out-of-range f32s are not wanted here
        q = abs(to_fraction(t))
        if q >= F(2) ** 128 - F(2) ** 103: continue
        if len(t) > 140: continue
        out.append(t)
    return out

seed, count = int(sys.argv[1]), int(sys.argv[2])
rnd = random.Random(seed)
texts = gen_texts(rnd, count)
L = ['export memory', 'enum V { A(f64), B(f32) }', 'type P = (a: f32, b: f64)']
exp = []
pos = lambda t: t[1:] if t.startswith('-') else t
for i, t in enumerate(texts):
    q = to_fraction(t)
    b32 = f32_round(q)
    b64 = f64_of(t)
    exp.append({'t': t, 'f32': b32, 'f64': hex(b64)})
    neg = '-' + t if not t.startswith('-') else t[1:]
    L.append(f"export func c{i}() -> f32 => {t}")
    L.append(f"export func cp{i}() -> f32 => ({t})")
    L.append(f"export func cn{i}() -> f32 => -({t})")
    L.append(f"export func ca{i}() -> f32 => {t}:f32")
    L.append(f"export func cw{i}() -> f64 => ({t}:f32):f64")
    L.append(f"export func c64_{i}() -> f64 => {t}")
    L.append(f"global g{i}: f32 = {t}")
    L.append(f"export func g{i}_() -> f32 => g{i}")
    L.append(f"global gn{i}: f32 = -({t})")
    L.append(f"export func gn{i}_() -> f32 => gn{i}")
    L.append(f"def d{i}: f32 = {t}")
    L.append(f"export func d{i}_() -> f32 => d{i}")
    L.append(f"export func dn{i}_() -> f32 => -d{i}")
    L.append(f"def u{i} = {t}")
    L.append(f"export func u{i}_() -> f32 => u{i}")
    L.append(f"export func u64_{i}() -> f64 => u{i}")
    L.append(f"export func l{i}() -> f32 {{\n  let x: f32 = {t}\n  return x\n}}")
    L.append(f"data o{i}: f32 = {t}")
    L.append(f"export func o{i}_() -> *f32 => o{i}")
    L.append(f"data od{i}: f32 = d{i}")
    L.append(f"export func od{i}_() -> *f32 => od{i}")
    L.append(f"data ow{i}: f64 = {t}:f32")
    L.append(f"export func ow{i}_() -> *f64 => ow{i}")
    L.append(f"data r{i}: *[3]f32 = [{t}; 3]")
    L.append(f"export func r{i}_() -> *[3]f32 => r{i}")
    L.append(f"export func m{i}(x: f32) -> u32 => match x {{\n  {t} => 1\n  _ => 0\n}}")
    L.append(f"global gs{i}: P = (a: {t}, b: {t})")
    L.append(f"export func gsa{i}() -> f32 => gs{i}.a")
    L.append(f"export func gsb{i}() -> f64 => gs{i}.b")
    L.append(f"export func ls{i}() -> f32 {{\n  let s: P = (a: {t}, b: {t})\n  return s.a\n}}")
    L.append(f"data ds{i}: *[1]P = [(a: {t}, b: {t})]")
    L.append(f"export func dsa{i}() -> f32 => ds{i}[0].a")
    L.append(f"export func dsb{i}() -> f64 => ds{i}[0].b")
    L.append(f"global gv{i}: V = B({t})")
    L.append(f"export func gv{i}_() -> f32 => if let B(z) = gv{i} {{ z }} else {{ 99.0 }}")
n = len(texts)
L.append(f"data arr: *[{n}]f32 = [{', '.join(texts)}]")
L.append(f"export func arr_() -> *[{n}]f32 => arr")
L.append(f"data arr64: *[{n}]f64 = [{', '.join(texts)}]")
L.append(f"export func arr64_() -> *[{n}]f64 => arr64")
L.append(f"data tab: *[{n}][2]f32 = [{', '.join(f'[{t}, {t}]' for t in texts)}]")
L.append(f"export func tab0(i: u32) -> f32 => if i < {n} {{ tab[i][0] }} else {{ 0.0 }}")
L.append(f"export func tab1(i: u32) -> f32 => if i < {n} {{ tab[i][1] }} else {{ 0.0 }}")
L.append(f"data neg: *[{n}]f32 = [{', '.join('-(' + t + ')' for t in texts)}]")
L.append(f"export func neg_() -> *[{n}]f32 => neg")
L.append(f"data dv: *[{n}]V = [{', '.join('B(' + t + ')' for t in texts)}]")
L.append(f"export func dv_() -> *[{n}]V => dv")
open(f"m{seed}.ents", 'w').write('\n'.join(L) + '\n')
json.dump(exp, open(f"m{seed}.json", 'w'))
