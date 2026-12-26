# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# drops hint assertions of rich_line.rs that Verus does not need, by halves, a function at a time
import re,subprocess,json,time,sys
P='crates/kyubi-core/src/rich_line.rs'
src=open(P).read()
SKIP=re.compile(r'example|lemma_own_summary|lemma_first_line_|_begins')
fns=[]
for m in re.finditer(r'^(?:    )?(?:pub )?(?:proof )?fn (\w+)',src,re.M): fns.append((m.start(),m.group(1)))
def owner(p):
    o=None
    for a,n in fns:
        if a<=p: o=n
    return o
def bal(i):
    d=0
    while True:
        c=src[i]
        if c in '([{': d+=1
        elif c in ')]}':
            d-=1
            if d==0: return i
        i+=1
cands={}
for m in re.finditer(r'^( +)assert(\(| forall)',src,re.M):
    p=m.start(); n=owner(p)
    if n is None or SKIP.search(n) : continue
    ls=src.rfind('\n',0,p)
    if m.group(2)=='(':
        e=bal(m.end()-1)
        if src[e+1]!=';': continue
        end=e+2
    else:
        # by {} only
        e=src.find(' by {',p)
        if src[e+4:e+6]!='{}': continue
        nxt=re.compile(r'^ +assert',re.M).search(src,p+8)
        if nxt and nxt.start()<e: continue
        end=e+6
    if src[end]!='\n': continue
    cands.setdefault(n,[]).append((p,end+1))
print({n:len(c) for n,c in cands.items()},flush=True)
def build(drop):
    s=src
    for a,b in sorted(drop,reverse=True): s=s[:a]+s[b:]
    return s
def run(drop):
    open(P,'w').write(build(drop))
    r=subprocess.run('cargo verus focus -p kyubi-core -- --verify-only-module rich_line --time-expanded --output-json',shell=True,capture_output=True,text=True)
    o,_=json.JSONDecoder().raw_decode(r.stdout[r.stdout.index('{'):])
    vr=o['verification-results']
    if vr['encountered-vir-error'] or 'times-ms' not in o: print(r.stderr[-3000:]); sys.exit(1)
    bad=set()
    for md in o['times-ms']['smt']['smt-run-module-times']:
        for f in md['function-breakdown']:
            if not f['success']: bad.add(f['function'].split('::')[-1])
    return bad,vr
# state per function: gone (dropped for good), kept, queue of chunks to try
gone={n:[] for n in cands}; queue={n:[list(c)] for n,c in cands.items()}
t0=time.time(); r=0
while any(queue.values()) and time.time()-t0<LIMIT if (LIMIT:=float(sys.argv[1])) else True:
    r+=1
    trial={n:q[0] for n,q in queue.items() if q}
    drop=[x for n in cands for x in gone[n]]+[x for c in trial.values() for x in c]
    bad,vr=run(drop)
    print('round',r,round(time.time()-t0),vr['errors'],sorted(bad),flush=True)
    un=bad-set(cands)
    if un: print('UNEXPECTED',un)
    for n,c in trial.items():
        queue[n].pop(0)
        if n not in bad: gone[n]+=c
        elif len(c)>1:
            h=len(c)//2; queue[n]=[c[:h],c[h:]]+queue[n]
final=[x for n in cands for x in gone[n]]
bad,vr=run(final)
print('final',vr,bad,'dropped',len(final),'of',sum(map(len,cands.values())),'left to try',{n:q for n,q in queue.items() if q})
open('out/trimmed.rs','w').write(build(final))
