"""Minimal KiCad schematic writer with pin-accurate placement."""
import uuid, math, copy, re
from sexp import parse, unq, q, find, find1, flatten, pins as sympins

import os
SYSLIB=(os.environ.get('KICAD10_SYMBOL_DIR') or os.environ.get('KICAD_SYMBOL_DIR') or '/usr/share/kicad/symbols').rstrip('/')+'/'
def U(seed): return str(uuid.uuid5(uuid.NAMESPACE_URL,'reffix/'+seed))
def fmt(v):
    v=round(v,4)
    return ('%.4f'%v).rstrip('0').rstrip('.') if v!=int(v) else str(int(v))
def dumps(x):
    if isinstance(x,str): return x
    return '('+' '.join(dumps(e) for e in x)+')'

def xform(px,py,rot,mirror):
    # lib (y up) -> screen offset (y down); KiCad applies rotation, then mirror
    x,y=px,-py
    r=math.radians(rot)
    c,s=round(math.cos(r)),round(math.sin(r))
    x,y=(x*c+y*s, -x*s+y*c)
    if mirror=='x': y=-y      # mirror about X axis (vertical flip)
    if mirror=='y': x=-x      # mirror about Y axis (horizontal flip)
    return (x,y)

class Inst:
    def __init__(self,sch,lib_id,ref,x,y,rot,mirror,pinlist):
        self.sch=sch;self.lib_id=lib_id;self.ref=ref;self.x=x;self.y=y;self.rot=rot;self.mirror=mirror;self.pinlist=pinlist
    def p(self,key):
        cands=[p for p in self.pinlist if p['num']==str(key)] or [p for p in self.pinlist if p['name']==str(key)]
        assert cands,(self.ref,key)
        pp=cands[0]; dx,dy=xform(pp['x'],pp['y'],self.rot,self.mirror)
        return (round(self.x+dx,4),round(self.y+dy,4))

class Sch:
    def __init__(self,title,paper='A2',libname='RefFix'):
        self.title=title;self.paper=paper;self.libname=libname
        self.libsyms={};self.items=[];self.insts={};self.n=0;self.custom={}
        self.pts_used=[]
        self.block=None; self.bb={}; self.item_block=[]
    def _sync(self):
        while len(self.item_block)<len(self.items): self.item_block.append(self.block)
    def translate(self,block,dx,dy):
        self._sync()
        def walk(e):
            if isinstance(e,list):
                if e and e[0] in ('at','xy','start','end') and len(e)>=3:
                    e[1]=fmt(float(e[1])+dx); e[2]=fmt(float(e[2])+dy)
                    return
                for c in e: walk(c)
        for it,b in zip(self.items,self.item_block):
            if b==block: walk(it)
        for inst in self.insts.values():
            if getattr(inst,'block',None)==block: inst.x+=dx; inst.y+=dy
        if block in self.bb:
            b=self.bb[block]; self.bb[block]=[b[0]+dx,b[1]+dy,b[2]+dx,b[3]+dy]
    def track(self,x,y):
        if self.block is None: return
        b=self.bb.setdefault(self.block,[x,y,x,y])
        b[0]=min(b[0],x);b[1]=min(b[1],y);b[2]=max(b[2],x);b[3]=max(b[3],y)
    def set_block(self,b):
        self._sync(); self.block=b
    def nid(self,k):
        self.n+=1; return U(f'{k}{self.n}')
    def addlib(self,lib_id,symexpr):
        self.libsyms[lib_id]=symexpr
    def libsym(self,lib_id):
        if lib_id in self.libsyms: return self.libsyms[lib_id]
        lib,name=lib_id.split(':')
        if lib==self.libname: return self.custom[name]
        s=flatten(SYSLIB+lib+'.kicad_sym',name)
        self.libsyms[lib_id]=s
        return s
    def sym(self,lib_id,ref,value,x,y,rot=0,mirror=None,fp='',props=None,dnp=False,in_bom=True,on_board=True,
            ref_at=None,val_at=None,ref_just=None,val_just=None,hide_ref=False,hide_val=False,unit=1,extra_hidden=None):
        s=self.libsym(lib_id); self.libsyms[lib_id]=s
        pl=sympins(s)
        inst=Inst(self,lib_id,ref,x,y,rot,mirror,pl); inst.block=self.block; self._sync()
        props=props or {}
        out=['symbol',['lib_id',q(lib_id)],['at',fmt(x),fmt(y),str(rot)]]
        if mirror: out.append(['mirror',mirror])
        out+= [['unit',str(unit)],['exclude_from_sim','no'],['in_bom','yes' if in_bom else 'no'],['on_board','yes' if on_board else 'no'],['dnp','yes' if dnp else 'no'],['uuid',q(U('sym'+ref))]]
        def prop(k,v,at,just=None,hide=False,size=1.27):
            if just and rot in (90,) and not mirror:
                just=just.replace('left','@').replace('right','left').replace('@','right')
            eff=['effects',['font',['size',fmt(size),fmt(size)]]]
            if just: eff.append(['justify']+just.split())
            pr=['property',q(k),q(v),['at',fmt(at[0]),fmt(at[1]),fmt(at[2] if len(at)>2 else (rot if rot in (90,270) else 0))]]
            if hide: pr.append(['hide','yes'])
            pr.append(eff); return pr
        ra=ref_at or (x+2.54,y-1.27); va=val_at or (x+2.54,y+1.27)
        out.append(prop('Reference',ref,ra,ref_just if ref_just is not None else 'left',hide_ref))
        out.append(prop('Value',value,va,val_just if val_just is not None else 'left',hide_val))
        out.append(prop('Footprint',fp,(x,y),None,True))
        out.append(prop('Datasheet',props.pop('Datasheet','~'),(x,y),None,True))
        for k,v in props.items(): out.append(prop(k,v,(x,y),None,True))
        nums=sorted(set(p['num'] for p in pl if p['unit'] in (0,unit)))
        for nmb in nums: out.append(['pin',q(nmb),['uuid',q(U(f'pin{ref}/{nmb}'))]])
        out.append(['instances',['project',q('reffix'),['path',q('/'+U('root')),['reference',q(ref)],['unit',str(unit)]]]])
        self.items.append(out); self.insts[ref]=inst
        for p in pl:
            if p['unit'] in (0,unit) and not p['hide']:
                self.track(*inst.p(p['num']))
        self.track(x,y)
        for (t,at,j,h) in ((ref,ra,ref_just,hide_ref),(value,va,val_just,hide_val)):
            if h: continue
            w=len(t)*1.0
            j=j if j is not None else 'left'
            x0=at[0]-(w if 'right' in j else (0 if 'left' in j else w/2))
            self.track(x0,at[1]-0.8); self.track(x0+w,at[1]+0.8)
        return inst
    def power(self,name,x,y,rot=0,lib=None):
        # name: GND / +3V3 / +5V ; positive rails use project symbols drawn like VDD
        lib_id=lib or ('power:GND' if name=='GND' else f'{self.libname}:{name}')
        self.n+=1; ref=f'#PWR{self.n:03d}'
        s=self.libsym(lib_id); self.libsyms[lib_id]=s
        out=['symbol',['lib_id',q(lib_id)],['at',fmt(x),fmt(y),str(rot)],['unit','1'],['exclude_from_sim','no'],['in_bom','yes'],['on_board','yes'],['dnp','no'],['uuid',q(U('pwr'+ref))],
             ['property',q('Reference'),q(ref),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Value'),q(name),['at',fmt(x),fmt(y+(3.81 if name=='GND' else -3.81)),'0']]+([['hide','yes']] if name=='GND' else [])+[['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Footprint'),q(''),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Datasheet'),q(''),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['pin',q('1'),['uuid',q(U('pp'+ref))]],
             ['instances',['project',q('reffix'),['path',q('/'+U('root')),['reference',q(ref)],['unit','1']]]]]
        self.items.append(out); self.track(x,y); self.track(x,y+(2.6 if name=='GND' else -4.6)); return (x,y)
    def flag(self,x,y,rot=0):
        self.n+=1; ref=f'#FLG{self.n:03d}'
        lib_id='power:PWR_FLAG'; s=self.libsym(lib_id)
        out=['symbol',['lib_id',q(lib_id)],['at',fmt(x),fmt(y),str(rot)],['unit','1'],['exclude_from_sim','no'],['in_bom','yes'],['on_board','yes'],['dnp','no'],['uuid',q(U('flg'+ref))],
             ['property',q('Reference'),q(ref),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Value'),q('PWR_FLAG'),['at',fmt(x),fmt(y-3.81),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Footprint'),q(''),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['property',q('Datasheet'),q(''),['at',fmt(x),fmt(y),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]],
             ['pin',q('1'),['uuid',q(U('fp'+ref))]],
             ['instances',['project',q('reffix'),['path',q('/'+U('root')),['reference',q(ref)],['unit','1']]]]]
        self.items.append(out)
    def wire(self,*pts,color=None):
        pts=[(round(a,4),round(b,4)) for a,b in pts]
        for a,b in zip(pts,pts[1:]):
            if a==b: continue
            assert a[0]==b[0] or a[1]==b[1], ('diagonal wire',a,b)
            st=['stroke',['width','0'],['type','default']]
            self.track(*a); self.track(*b)
            self.items.append(['wire',['pts',['xy',fmt(a[0]),fmt(a[1])],['xy',fmt(b[0]),fmt(b[1])]],st,['uuid',q(self.nid('w'))]])
    def junction(self,x,y):
        self.items.append(['junction',['at',fmt(x),fmt(y)],['diameter','0'],['color','0','0','0','0'],['uuid',q(self.nid('j'))]])
    def nc(self,pt):
        self.items.append(['no_connect',['at',fmt(pt[0]),fmt(pt[1])],['uuid',q(self.nid('nc'))]])
    def label(self,name,pt,rot=0,shape='passive',kind='global_label',color=None,size=1.27):
        # rot 0: label extends to the right of pt (text left-justified); 180: extends to the left
        just='left' if rot in (0,90) else 'right'
        font=['font',['size',fmt(size),fmt(size)]]
        if color: font.append(['color']+[str(c) for c in color]+['1'])
        it=[kind,q(name)]
        if kind=='global_label': it.append(['shape',shape])
        it+=[['at',fmt(pt[0]),fmt(pt[1]),str(rot)],['fields_autoplaced','yes'],['effects',font,['justify',just]],['uuid',q(self.nid('l'))]]
        if kind=='global_label':
            it.append(['property',q('Intersheetrefs'),q('${INTERSHEET_REFS}'),['at',fmt(pt[0]),fmt(pt[1]),'0'],['hide','yes'],['effects',['font',['size','1.27','1.27']]]])
        self.items.append(it)
        w=len(name)*1.05+3.0
        if rot==0: self.track(pt[0]+w,pt[1]-1.3); self.track(pt[0]+w,pt[1]+1.3)
        elif rot==180: self.track(pt[0]-w,pt[1]-1.3); self.track(pt[0]-w,pt[1]+1.3)
        elif rot==90: self.track(pt[0]-1.3,pt[1]-w)
        else: self.track(pt[0]+1.3,pt[1]+w)
    def text(self,s,x,y,size=1.27,bold=False,just='left',color=None,italic=False):
        font=['font',['size',fmt(size),fmt(size)]]
        if bold: font.append(['bold','yes'])
        if italic: font.append(['italic','yes'])
        if color: font.append(['color']+[str(c) for c in color]+['1'])
        self.items.append(['text',q(s),['exclude_from_sim','no'],['at',fmt(x),fmt(y),'0'],['effects',font,['justify',just,'top']],['uuid',q(self.nid('t'))]])
    def rect(self,x1,y1,x2,y2,color=(0,0,0),fill=None,width=0.3,dash='dash'):
        st=['stroke',['width',fmt(width)],['type',dash],['color']+[str(c) for c in color]+['1']]
        fl=['fill',['type','color'],['color']+[str(c) for c in fill]] if fill else ['fill',['type','none']]
        self.items.append(['rectangle',['start',fmt(x1),fmt(y1)],['end',fmt(x2),fmt(y2)],st,fl,['uuid',q(self.nid('r'))]])
    def write(self,path,date='2026-10-20',rev='A',company='StratumZero / OrbitalCommons',comments=()):
        libs=[]
        for lid,s in sorted(self.libsyms.items()):
            s=copy.deepcopy(s); s[1]=q(lid)
            libs.append(s)
        tb=['title_block',['title',q(self.title)],['date',q(date)],['rev',q(rev)],['company',q(company)]]+[['comment',str(i+1),q(c)] for i,c in enumerate(comments)]
        doc=['kicad_sch',['version','20250114'],['generator','"eeschema"'],['generator_version','"9.0"'],['uuid',q(U('root'))],['paper',q(self.paper)],tb,['lib_symbols']+libs]+self.items+[['sheet_instances',['path','"/"',['page','"1"']]],['embedded_fonts','no']]
        open(path,'w').write(dumps(doc)+'\n')
