# python3 cmp.py a.jsonl b.jsonl [--all]: print files whose results differ (or all)
import json, sys
a = {json.loads(l)['f']: json.loads(l) for l in open(sys.argv[1]) if l.strip()}
b = {json.loads(l)['f']: json.loads(l) for l in open(sys.argv[2]) if l.strip()}
allp = '--all' in sys.argv
def show(r):
    if 'load' in r: return ['LOAD ' + ' | '.join(r['load'])]
    if 'throw' in r: return ['THROW ' + r['throw']]
    s = list(r.get('errs', []))
    if not s: s = ['OK' + (' wat=' + str(r.get('wat')) if isinstance(r.get('wat'), str) else '') + (' watT=' + str(r.get('watT')) if isinstance(r.get('watT'), str) else '')]
    return s
n = 0
for f in a:
    x, y = show(a[f]), show(b[f])
    if x != y or allp:
        n += 1
        print('###', f)
        print('   old:', *x, sep='\n      ') if x != y else None
        print('   new:' if x != y else '   both:', *y, sep='\n      ')
print('differ:', n, 'of', len(a))
