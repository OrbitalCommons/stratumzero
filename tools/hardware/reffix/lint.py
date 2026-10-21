"""Geometric lint on the generated schematic: pins on wire interiors, T-joins without junctions, overlapping wires."""
def lint(s):
    from sexp import unq
    wires=[]; juncs=set(); ncs=set()
    for it in s.items:
        if it[0]=='wire':
            p=it[1]; a=(float(p[1][1]),float(p[1][2])); b=(float(p[2][1]),float(p[2][2])); wires.append((a,b))
        if it[0]=='junction': juncs.add((round(float(it[1][1]),3),round(float(it[1][2]),3)))
    pins=[]
    for ref,inst in s.insts.items():
        for p in inst.pinlist:
            if p['hide']: continue
            pins.append((ref,p['num'],inst.p(p['num'])))
    # power symbols are not in insts; ignore
    def inside(pt,w):
        (x1,y1),(x2,y2)=w; x,y=pt
        if x1==x2==x and min(y1,y2)<y<max(y1,y2): return True
        if y1==y2==y and min(x1,x2)<x<max(x1,x2): return True
        return False
    issues=[]
    for ref,num,pt in pins:
        for w in wires:
            if inside(pt,w) and (round(pt[0],3),round(pt[1],3)) not in juncs: issues.append(f'pin {ref}.{num} at {pt} lies inside wire {w} without junction')
    ends={}
    for w in wires:
        for e in w: ends[(round(e[0],3),round(e[1],3))]=ends.get((round(e[0],3),round(e[1],3)),0)+1
    for e in ends:
        for w in wires:
            if inside(e,w) and e not in juncs: issues.append(f'T-join without junction at {e}')
    for i,w in enumerate(wires):
        for v in wires[i+1:]:
            (a,b),(c,d)=w,v
            if a[0]==b[0]==c[0]==d[0]:
                lo=max(min(a[1],b[1]),min(c[1],d[1])); hi=min(max(a[1],b[1]),max(c[1],d[1]))
                if hi-lo>1e-6: issues.append(f'overlapping vertical wires {w} {v}')
            if a[1]==b[1]==c[1]==d[1]:
                lo=max(min(a[0],b[0]),min(c[0],d[0])); hi=min(max(a[0],b[0]),max(c[0],d[0]))
                if hi-lo>1e-6: issues.append(f'overlapping horizontal wires {w} {v}')
    # junction count check: points where >=3 wire ends/pins meet need a junction
    cnt={}
    for e,n in ends.items(): cnt[e]=n
    for ref,num,pt in pins:
        k=(round(pt[0],3),round(pt[1],3))
        if k in cnt: cnt[k]+=1
    for e,n in cnt.items():
        if n>=3 and e not in juncs: issues.append(f'{n}-way node without junction at {e}')
    return issues

def auto_junctions(s):
    """add junctions where >=3 wire ends/pins meet (KiCad does not draw these automatically from a file)."""
    import re
    juncs=set()
    for it in s.items:
        if it[0]=='junction': juncs.add((round(float(it[1][1]),3),round(float(it[1][2]),3)))
    wires=[]
    for it in s.items:
        if it[0]=='wire':
            p=it[1]; wires.append(((float(p[1][1]),float(p[1][2])),(float(p[2][1]),float(p[2][2]))))
    cnt={}
    for w in wires:
        for e in w:
            k=(round(e[0],3),round(e[1],3)); cnt[k]=cnt.get(k,0)+1
    for ref,inst in s.insts.items():
        for p in inst.pinlist:
            if p['hide']: continue
            k=tuple(round(v,3) for v in inst.p(p['num']))
            if k in cnt: cnt[k]+=1
    added=[]
    for k,n in cnt.items():
        if n>=3 and k not in juncs:
            s.junction(*k); added.append(k)
    return added
