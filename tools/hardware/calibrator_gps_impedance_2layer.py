#!/usr/bin/env python3
"""Reproduce the two-layer JLCPCB coated grounded-coplanar sweep (geometry only, no PCB upload).

Assumes 1.6 mm two-layer FR4: ~1.53 mm dielectric, Er 4.5, 35 um copper. Writes
boards/gps-time-calibrator/docs/rf/gps-feed-jlc-2layer.json. Requires websocket-client.
"""
import websocket,urllib.request,json,uuid,hashlib
from pathlib import Path
D=Path(__file__).resolve().parents[2]/'boards/gps-time-calibrator/docs/rf';uid=uuid.uuid4().hex
ws=websocket.create_connection('wss://tools.jlc.com/jlcTools/webSocket/'+uid,timeout=25)
def z(H,Er,W,gap,T=.035):
    p={'dCalculateMode':3,'H1':H/.0254,'Er1':Er,'W1':W/.0254,'W2':W/.0254-.5,'G1':40,'D1':gap/.0254,'T1':T/.0254,'C1':1.2,'C2':.6,'CEr':3.8,'isLinkComputingMode':False,'W2LinkW1Incr':.5,'ZoTol':.5}
    aid=uuid.uuid4().hex;body={'accessId':aid,'impedance_calc_mark':'CoatedCoplanarWaveguideWithLowerGnd1B','paramMd5':hashlib.md5(json.dumps(p,separators=(',',':')).encode()).hexdigest(),'impedance_calc_arg':p,'uuid':uid}
    urllib.request.urlopen(urllib.request.Request('https://jlcpcb.com/api/jlcTools/impedance/calc',data=json.dumps(body).encode(),headers={'Content-Type':'application/json'}),timeout=20).read()
    while True:
        m=json.loads(ws.recv())
        if m.get('accessId')==aid:break
    r=m.get('impedance_calc_result') or {}
    return r.get('dImpedance'),r.get('dErEff'),body,m
out=[]
zz=z(.2104,4.4,.26,.15);out.append({'case':'4L reference','H':.2104,'Er':4.4,'W':.26,'gap':.15,'Z':zz[0],'request':zz[2],'response':zz[3]});print('4L check',zz[0])
for gap in [.15,.20,.25]:
    for W in [.26,.4,.5,.6,.7,.8,.9,1.0,1.1,1.2,1.4]:
        r=z(1.53,4.5,W,gap);out.append({'case':'2L nominal','H':1.53,'Er':4.5,'W':W,'gap':gap,'Z':r[0],'ErEff':r[1],'request':r[2],'response':r[3]});print(gap,W,r[0],flush=True)
(D/'gps-feed-jlc-2layer.json').write_text(json.dumps(out,indent=1)+'\n')
ws.close()
