import re
def tokenize(s):
    return re.findall(r'\(|\)|"(?:\\.|[^"\\])*"|[^\s()]+', s)
def parse(s):
    toks=tokenize(s); pos=0
    def rd():
        nonlocal pos
        t=toks[pos]; pos+=1
        if t=='(':
            l=[]
            while toks[pos]!=')': l.append(rd())
            pos+=1; return l
        return t
    out=[]
    while pos<len(toks): out.append(rd())
    return out
def unq(t): return t[1:-1].replace('\\"','"').replace('\\\\','\\') if isinstance(t,str) and t.startswith('"') else t
def q(s): return '"'+str(s).replace('\\','\\\\').replace('"','\\"').replace('\n','\\n')+'"'
def dump(x,ind=0):
    if isinstance(x,str): return x
    if all(isinstance(e,str) for e in x) or len(x)<=3 and not any(isinstance(e,list) and len(e)>4 for e in x):
        return '('+' '.join(dump(e) for e in x)+')'
    s='('+' '.join(dump(e) for e in x[:2] if isinstance(e,str))
    rest=x[2:] if isinstance(x[1],str) else x[1:]
    if not isinstance(x[1],str): s='('+x[0]
    for e in rest: s+='\n'+'  '*(ind+1)+dump(e,ind+1)
    return s+')'
def find(l,key): return [e for e in l if isinstance(e,list) and e and e[0]==key]
def find1(l,key):
    r=find(l,key); return r[0] if r else None
_libcache={}
def load_lib(path):
    if path not in _libcache:
        _libcache[path]=parse(open(path).read())[0]
    return _libcache[path]
def get_symbol(path,name):
    lib=load_lib(path)
    for s in find(lib,'symbol'):
        if unq(s[1])==name: return s
    raise KeyError(name)
def flatten(path,name):
    """return a deep-copied symbol with extends resolved"""
    import copy
    s=copy.deepcopy(get_symbol(path,name))
    ext=find1(s,'extends')
    if ext:
        parent=flatten(path,unq(ext[1]))
        pname=unq(parent[1])
        # take parent's graphics/pins subunits, rename
        body=[e for e in parent if isinstance(e,list) and e[0]=='symbol']
        for b in body:
            b[1]=q(unq(b[1]).replace(pname,name,1))
        props={unq(p[1]):p for p in find(s,'property')}
        newp=[]
        for e in parent[2:]:
            if isinstance(e,list) and e[0]=='property' and unq(e[1]) in props: newp.append(props.pop(unq(e[1])))
            elif isinstance(e,list) and e[0]=='symbol': continue
            else: newp.append(e)
        newp+=list(props.values())
        s=['symbol',q(name)]+newp+body
    return s
def pins(sym):
    out=[]
    def walk(l,unit):
        for e in l:
            if isinstance(e,list):
                if e[0]=='symbol' and len(e)>1 and isinstance(e[1],str) and e[1].startswith('"'):
                    m=re.search(r'_(\d+)_(\d+)"$',e[1]); walk(e,int(m.group(1)) if m else unit)
                elif e[0]=='pin':
                    at=find1(e,'at'); nm=unq(find1(e,'name')[1]); num=unq(find1(e,'number')[1]); ln=find1(e,'length')
                    out.append(dict(type=e[1],shape=e[2],x=float(at[1]),y=float(at[2]),a=float(at[3]) if len(at)>3 else 0,len=float(ln[1]),name=nm,num=num,unit=unit,hide=('hide' in e) or bool(find1(e,'hide'))))
    walk(sym,0); return out
