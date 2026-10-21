"""Project symbols for the reference fixture (RefFix library)."""
import copy, re
from sexp import parse, unq, q, find, find1, flatten, pins as sympins
from schlib import SYSLIB, dumps

def E(size=1.27):
    return ['effects',['font',['size',str(size),str(size)]]]
def prop(k,v,x=0,y=0,hide=False,just=None):
    p=['property',q(k),q(v),['at',str(x),str(y),'0']]
    if hide: p.append(['hide','yes'])
    e=E()
    if just: e.append(['justify',just])
    p.append(e); return p
def pin(typ,x,y,ang,length,name,num,hide=False,shape='line'):
    p=['pin',typ,shape,['at',str(x),str(y),str(ang)],['length',str(length)]]
    if hide: p.append(['hide','yes'])
    p+= [['name',q(name),E()],['number',q(num),E()]]
    return p

def power_like_vdd(name):
    v=copy.deepcopy(flatten(SYSLIB+'power.kicad_sym','VDD'))
    t=parse(dumps(v).replace('"VDD_','"'+name+'_'))[0]
    t[1]=q(name)
    for p in find(t,'property'):
        k=unq(p[1])
        if k=='Value': p[2]=q(name)
        if k=='Description': p[2]=q(f'Power symbol creates a global label with name "{name}" (VDD-style outline arrow)')
    for e in t:
        if isinstance(e,list) and e[0]=='symbol':
            for pn in find(e,'pin'):
                find1(pn,'name')[1]=q(name)
    return t

# ---------------- ZED-F9T-10B ----------------
F9T_PINS={ # number: (name, type)  -- from ZED-F9T-10B data sheet UBX-20033635 R09, Table 8
 '1':('GND','passive'),'2':('RF_IN','input'),'3':('GND','passive'),'4':('ANT_DETECT','input'),'5':('ANT_OFF','output'),
 '6':('ANT_SHORT_N','input'),'7':('VCC_RF','power_out'),'12':('GND','passive'),'14':('GND','passive'),
 '19':('GEOFENCE_STAT','output'),'26':('RXD2','input'),'27':('TXD2','output'),'32':('GND','passive'),
 '33':('VCC','power_in'),'34':('VCC','passive'),'36':('V_BCKP','power_in'),'37':('GND','passive'),'38':('V_USB','power_in'),
 '39':('USB_DM','bidirectional'),'40':('USB_DP','bidirectional'),'41':('GND','passive'),'42':('TXD/SPI_SDO','output'),
 '43':('RXD/SPI_SDI','input'),'44':('SDA/SPI_CS_N','bidirectional'),'45':('SCL/SPI_CLK','bidirectional'),
 '47':('D_SEL','input'),'48':('GND','power_in'),'49':('RESET_N','input'),'50':('SAFEBOOT_N','input'),'51':('EXTINT','input'),
 '52':('EXTINT2','input'),'53':('TIMEPULSE','output'),'54':('TIMEPULSE2','output'),'55':('GND','passive'),
}
for n in [8,9,10,11,13,15,16,17,18,20,21,22,23,24,25,28,29,30,31,35,46]:
    F9T_PINS[str(n)]=('Reserved','no_connect')

W=17.78; H=35.56; PL=5.08
F9T_LAYOUT={ # num: (x,y,angle)   lib coordinates (y up)
 # left side: RF and antenna supervisor, then unused
 '2':(-W-PL, 27.94,0),'5':(-W-PL,20.32,0),'7':(-W-PL,7.62,0),'6':(-W-PL,0,0),'4':(-W-PL,-5.08,0),
 '26':(-W-PL,-12.7,0),'27':(-W-PL,-15.24,0),'39':(-W-PL,-20.32,0),'40':(-W-PL,-22.86,0),'19':(-W-PL,-27.94,0),
 # right side: host interface, control, time pulses
 '42':(W+PL,27.94,180),'43':(W+PL,25.4,180),'44':(W+PL,20.32,180),'45':(W+PL,17.78,180),'47':(W+PL,12.7,180),
 '49':(W+PL,7.62,180),'50':(W+PL,0,180),'51':(W+PL,-7.62,180),'52':(W+PL,-10.16,180),
 '53':(W+PL,-17.78,180),'54':(W+PL,-25.4,180),
 # top: supplies
 '33':(-2.54,H+PL,270),'34':(-2.54,H+PL,270),'36':(2.54,H+PL,270),
 # bottom: V_USB (tied to GND, USB unused) and ground
 '38':(-7.62,-H-PL,90),
}
for n in ['1','3','12','14','32','37','41','48','55']: F9T_LAYOUT[n]=(0,-H-PL,90)

def zed_f9t():
    s=['symbol',q('ZED-F9T-10B'),['pin_names',['offset','1.016']],['exclude_from_sim','no'],['in_bom','yes'],['on_board','yes'],
       prop('Reference','U',0,H+2.54+0,False,'left'),prop('Value','ZED-F9T-10B',0,-H-2.54,False,'left'),
       prop('Footprint','RF_GPS:ublox_ZED',0,0,True),
       prop('Datasheet','https://content.u-blox.com/sites/default/files/ZED-F9T-10B_DataSheet_UBX-20033635.pdf',0,0,True),
       prop('Description','u-blox ZED-F9T-10B L1/L5 multi-band GNSS timing module, LGA-54 + 48 centre GND pads (pad 55), 17 x 22 mm',0,0,True),
       prop('ki_keywords','GNSS timing ublox ZED F9T',0,0,True),prop('ki_fp_filters','ublox*ZED*',0,0,True)]
    body=['symbol',q('ZED-F9T-10B_0_1'),['rectangle',['start',str(-W),str(H)],['end',str(W),str(-H)],['stroke',['width','0.254'],['type','default']],['fill',['type','background']]]]
    pl=['symbol',q('ZED-F9T-10B_1_1')]
    first_gnd=True
    for num,(name,typ) in sorted(F9T_PINS.items(),key=lambda kv:int(kv[0])):
        if typ=='no_connect':
            pl.append(pin('no_connect',0,0,0,0,name,num,hide=True)); continue
        x,y,a=F9T_LAYOUT[num]
        hide=False
        if name=='GND' and num!='48': hide=True
        if num=='34': hide=True
        pl.append(pin(typ,x,y,a,PL,name,num,hide=hide))
    s+= [body,pl,['embedded_fonts','no']]
    return s

# ---------------- USB-C with CC pins on the bottom edge ----------------
def usb_c():
    s=copy.deepcopy(flatten(SYSLIB+'Connector.kicad_sym','USB_C_Receptacle_USB2.0_16P'))
    name='USB_C_Receptacle_USB2.0_16P_CC'
    t=parse(dumps(s).replace('"USB_C_Receptacle_USB2.0_16P_','"'+name+'_'))[0]; t[1]=q(name)
    for e in t:
        if isinstance(e,list) and e[0]=='symbol':
            # drop the pin tick marks for CC1/CC2 (right edge, y=10.16/7.62)
            # SBU1/SBU2 move up into the old CC slots (their tick marks stay); drop the ticks at the old SBU slots
            e[:]=[g for g in e if not (isinstance(g,list) and g[0]=='rectangle' and find1(g,'start')[1]=='10.16' and find1(g,'start')[2] in ('-12.446','-14.986'))]
            for pn in find(e,'pin'):
                num=unq(find1(pn,'number')[1]); at=find1(pn,'at')
                if num=='A5': at[1:4]=['5.08','-22.86','90']
                if num=='B5': at[1:4]=['7.62','-22.86','90']
                if num=='A8': at[1:4]=['15.24','10.16','180']
                if num=='B8': at[1:4]=['15.24','7.62','180']
    for p in find(t,'property'):
        if unq(p[1])=='Value': p[2]=q(name)
        if unq(p[1])=='Description': p[2]=q('USB 2.0-only 16P Type-C receptacle; CC1/CC2 drawn on the bottom edge, SBU1/SBU2 moved up (pins identical to Connector:USB_C_Receptacle_USB2.0_16P)')
    return t

# ---------------- 74AHCT1G125 with /OE on the bottom edge ----------------
def ahct125():
    s=copy.deepcopy(flatten(SYSLIB+'74xGxx.kicad_sym','74AHCT1G125'))
    name='74AHCT1G125_OEB'
    t=parse(dumps(s).replace('"74AHCT1G125_','"'+name+'_').replace('"74LVC1G125_','"'+name+'_'))[0]; t[1]=q(name)
    for e in t:
        if isinstance(e,list) and e[0]=='symbol':
            for pn in find(e,'pin'):
                num=unq(find1(pn,'number')[1]); at=find1(pn,'at')
                if num=='1': at[1:4]=['0','-10.16','90']
    for p in find(t,'property'):
        if unq(p[1])=='Value': p[2]=q(name)
        if unq(p[1])=='Footprint': p[2]=q('Package_TO_SOT_SMD:SOT-23-5')
    return t

def check_same_pins(orig,mod,label):
    a=sorted((p['num'],p['name'],p['type']) for p in sympins(orig))
    b=sorted((p['num'],p['name'],p['type']) for p in sympins(mod))
    assert a==b,(label,set(a)^set(b))
    return len(a)

def all_custom():
    c={}
    c['+3V3']=power_like_vdd('+3V3'); c['+5V']=power_like_vdd('+5V')
    c['ZED-F9T-10B']=zed_f9t()
    c['USB_C_Receptacle_USB2.0_16P_CC']=usb_c()
    c['74AHCT1G125_OEB']=ahct125()
    # verbatim copy of Connector:Conn_Coaxial (its arcs are re-normalised by `kicad-cli sch upgrade`,
    # which otherwise trips ERC lib_symbol_mismatch against the installed library)
    c['Conn_Coaxial']=copy.deepcopy(flatten(SYSLIB+'Connector.kicad_sym','Conn_Coaxial'))
    report=[]
    report.append(('USB_C_Receptacle_USB2.0_16P_CC',check_same_pins(flatten(SYSLIB+'Connector.kicad_sym','USB_C_Receptacle_USB2.0_16P'),c['USB_C_Receptacle_USB2.0_16P_CC'],'usbc')))
    report.append(('Conn_Coaxial',check_same_pins(flatten(SYSLIB+'Connector.kicad_sym','Conn_Coaxial'),c['Conn_Coaxial'],'coax')))
    report.append(('74AHCT1G125_OEB',check_same_pins(flatten(SYSLIB+'74xGxx.kicad_sym','74AHCT1G125'),c['74AHCT1G125_OEB'],'ahct')))
    # F9T: pin numbers identical to the ZED footprint pads and to the KiCad ZED-F9P symbol
    f9p=set(p['num'] for p in sympins(flatten(SYSLIB+'RF_GPS.kicad_sym','ZED-F9P')))
    f9t=set(p['num'] for p in sympins(c['ZED-F9T-10B']))
    assert f9p==f9t==set(str(i) for i in range(1,56)),(f9p^f9t)
    report.append(('ZED-F9T-10B',len(sympins(c['ZED-F9T-10B']))))
    return c,report

if __name__=='__main__':
    c,r=all_custom(); print(r)
