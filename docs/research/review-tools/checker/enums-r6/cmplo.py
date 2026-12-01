# python3 cmplo.py old new oracle: for each case, old / new (without the clash and prelude) vs the oracle
import json, sys
def load(p): return {json.loads(l)['f']: json.loads(l) for l in open(p) if l.strip()}
o, n, r = load(sys.argv[1]), load(sys.argv[2]), load(sys.argv[3])
def errs(x):
    if 'load' in x: return ['LOAD']
    if 'throw' in x: return ['THROW ' + x['throw'][:100]]
    return [e for e in x.get('errs', []) if not e.startswith('10:6 ') and not e.startswith("5:15 '-'")]
mode = sys.argv[4] if len(sys.argv) > 4 else 'diff'
cnt = 0
for f in sorted(n):
    eo, en, er = errs(o[f]), errs(n[f]), errs(r[f])
    if mode == 'diff' and en == er: continue
    if mode == 'chg' and en == eo: continue
    cnt += 1
    print('###', f)
    print('   old:', eo)
    print('   new:', en)
    print('   orc:', er)
print('cases:', cnt, file=sys.stderr)
