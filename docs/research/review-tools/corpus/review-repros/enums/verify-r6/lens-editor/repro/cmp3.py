import json,collections,sys
B='$WORK/out/'
def load(w):
    d={}
    for l in open(B+f'rs.{w}.jsonl'):
        try: r=json.loads(l)
        except Exception: continue
        d[(r['file'],r['at'],r['new'])]=r
    return d
p=load('prev');h=load('head')
v=lambda r: r['verdict']+('/'+r['would'] if r.get('would') else '')
out=open(B+'rs-summary.txt','w')
print('prev',len(p),'head',len(h),file=out)
print('head verdicts',collections.Counter(v(r) for r in h.values()),file=out)
print('prev verdicts',collections.Counter(v(r) for r in p.values()),file=out)
c=collections.Counter((v(p[k]),v(h[k])) for k in h if k in p)
for t,n in sorted(c.items(),key=lambda x:-x[1]): print(t,n,file=out)
# through at head but adds an error
bad=[h[k] for k in h if h[k]['verdict']=='diff']
print('\nthrough at head with an added error:',len(bad),file=out)
for r in bad[:30]: print(' ',r['file'],r['at'],r['old'],'->',r['new'],'lost',r.get('want'),'extra',r.get('got'),file=out)
# newly refused though same
fr=[k for k in h if k in p and p[k]['verdict']!='refused' and h[k]['verdict']=='refused' and h[k].get('would')=='same']
print('\nnewly refused, would recheck the same:',len(fr),collections.Counter(h[k]['file'] for k in fr),file=out)
for k in fr[:60]: print(' ',k[0].split('/')[-1],k[1],h[k]['old'],'->',k[2],'|',h[k].get('why','')[:120],file=out)
# newly refused (diff/fewer)
nr=[k for k in h if k in p and p[k]['verdict']!='refused' and h[k]['verdict']=='refused' and h[k].get('would')!='same']
print('\nnewly refused, would change errors:',len(nr),collections.Counter((p[k]['verdict'],h[k].get('would')) for k in nr),file=out)
# refused same at both
both=[k for k in h if k in p and h[k]['verdict']=='refused' and h[k].get('would')=='same' and p[k]['verdict']=='refused']
print('\nrefused at both, would recheck the same:',len(both),collections.Counter(h[k].get('why','')[:40] for k in both).most_common(8),file=out)
# newly through
nt=[k for k in h if k in p and p[k]['verdict']=='refused' and h[k]['verdict']!='refused']
print('\nnewly through:',len(nt),collections.Counter(v(h[k]) for k in nt),file=out)
for k in nt[:30]: print(' ',k[0].split('/')[-1],k[1],h[k]['old'],'->',k[2],v(h[k]),file=out)
out.close()
