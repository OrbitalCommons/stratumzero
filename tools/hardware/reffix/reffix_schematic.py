#!/usr/bin/env python3
"""Generate the StratumZero reference-fixture schematic.

Writes boards/reference-fixture/{reffix.kicad_sch, reffix.kicad_pro, RefFix.kicad_sym,
sym-lib-table, fp-lib-table}, upgrades them to the installed KiCad's native format, then
checks the netlist against expect.py, runs ERC and exports reffix-schematic.pdf.

The generator is destructive: it rewrites the schematic from scratch. Re-run it after
editing this script, not after hand edits in Eeschema (port those back here first).

Usage: python3 tools/hardware/reffix/reffix_schematic.py [--no-export]
"""
import sys, os, subprocess
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from schlib import Sch, fmt
from symbols import all_custom
from parts import P

REPO = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
OUT = os.path.join(REPO, 'boards', 'reference-fixture', 'reffix.kicad_sch')
G = 2.54

s = Sch('StratumZero reference fixture', 'A2')
custom, SYMCHECK = all_custom()
s.custom.update(custom)
LIB = 'RefFix'

COL = {
    'USB': (128, 0, 160), 'UART': (204, 102, 0), 'I2C': (0, 90, 200), 'CTRL': (130, 80, 0),
    'PPS': (210, 0, 0), '10M': (0, 140, 0), 'PD': (0, 130, 150), 'RF': (170, 0, 90),
}
NETCOL = {}


def meta(key):
    mpn, man, lcsc, fp = P[key]
    props = {}
    if mpn: props['MPN'] = mpn
    if man: props['Manufacturer'] = man
    if lcsc: props['LCSC'] = lcsc
    return props, fp


# ---------------------------------------------------------------- passives
def R(ref, val, x, y, rot=0, dnp=False, key=None, tl=None):
    """Resistor centred at (x,y). rot 0 = vertical (pin1 top), 90 = horizontal (pin1 left)."""
    props, fp = meta(key or val)
    shown = val + (' DNP' if dnp else '')
    if rot == 0:
        side = tl or 'r'
        if side == 'r':
            ra, va, j = (x + 1.778, y - 1.016), (x + 1.778, y + 1.27), 'left'
        else:
            ra, va, j = (x - 1.778, y - 1.016), (x - 1.778, y + 1.27), 'right'
    else:
        ra, va, j = (x, y - 2.286), (x, y + 2.286), None
        if tl == 'up':
            ra, va = (x, y - 4.064), (x, y - 2.286)
        if tl == 'down':
            ra, va = (x, y + 2.286), (x, y + 4.064)
    return s.sym('Device:R_Small_US', ref, shown, x, y, rot=rot, fp=fp, props=props, dnp=dnp,
                 ref_at=ra, val_at=va, ref_just=j or '', val_just=j or '')


def C(ref, val, x, y, rot=0, dnp=False, key=None, tl=None):
    props, fp = meta(key or val)
    shown = val + (' DNP' if dnp else '')
    if rot == 0:
        if (tl or 'r') == 'r':
            ra, va, j = (x + 2.54, y - 1.016), (x + 2.54, y + 1.27), 'left'
        else:
            ra, va, j = (x - 2.54, y - 1.016), (x - 2.54, y + 1.27), 'right'
    else:
        ra, va, j = (x, y - 3.302), (x, y + 3.302), None
        if tl == 'up':
            ra, va = (x, y - 5.08), (x, y - 3.302)
        if tl == 'down':
            ra, va = (x, y + 3.302), (x, y + 5.08)
    return s.sym('Device:C', ref, shown, x, y, rot=rot, fp=fp, props=props, dnp=dnp,
                 ref_at=ra, val_at=va, ref_just=j or '', val_just=j or '')


def Lind(ref, val, x, y, key=None):
    props, fp = meta(key or val)
    return s.sym('Device:L', ref, val, x, y, rot=0, fp=fp, props=props,
                 ref_at=(x + 1.778, y - 1.016), val_at=(x + 1.778, y + 1.27), ref_just='left', val_just='left')


def LED(ref, val, x, y, key, color='', tl='r'):
    """Vertical LED, anode at top (x, y-3.81), cathode at bottom."""
    props, fp = meta(key)
    if tl == 'r':
        ra, va, j = (x + 2.54, y - 1.016), (x + 2.54, y + 1.27), 'left'
    else:
        ra, va, j = (x - 2.54, y - 1.016), (x - 2.54, y + 1.27), 'right'
    return s.sym('Device:LED', ref, val, x, y, rot=90, fp=fp, props=props, ref_at=ra, val_at=va,
                 ref_just=j, val_just=j)


def gnd(pt):
    return s.power('GND', pt[0], pt[1])


def pwr(name, pt):
    return s.power(name, pt[0], pt[1])


def W(*pts):
    s.wire(*pts)


def lab(name, pt, rot=0, grp=None, shape='bidirectional'):
    NETCOL[name] = grp
    s.label(name, pt, rot=rot, shape=shape, color=COL.get(grp))


def TP(ref, net, pt, val=None, tl='r'):
    """Test point with its pin at pt (symbol drawn above)."""
    props, fp = meta('TP')
    x, y = pt
    if tl == 'r':
        ra, va, j = (x + 1.27, y - 3.81), (x + 1.27, y - 2.032), 'left'
    else:
        ra, va, j = (x - 1.27, y - 3.81), (x - 1.27, y - 2.032), 'right'
    return s.sym('Connector:TestPoint', ref, val or net, x, y, fp=fp, props=props,
                 ref_at=ra, val_at=va, ref_just=j, val_just=j)


def SMA(ref, name, pt, left=False):
    """Edge SMA. Centre pin at pt. left=True -> connector on the left of the signal (mirrored)."""
    props, fp = meta('SMA')
    x, y = pt
    if left:
        cx = x - 5.08
        inst = s.sym(f'{LIB}:Conn_Coaxial', ref, name, cx, y, mirror='y', fp=fp, props=props,
                     ref_at=(cx - 1.27, y - 4.318), val_at=(cx - 1.27, y - 2.794), ref_just='right', val_just='right')
    else:
        cx = x + 5.08
        inst = s.sym(f'{LIB}:Conn_Coaxial', ref, name, cx, y, fp=fp, props=props,
                     ref_at=(cx + 1.27, y - 4.318), val_at=(cx + 1.27, y - 2.794), ref_just='left', val_just='left')
    gnd(inst.p('2'))
    return inst


def cap_down(ref, val, x, ytop, dnp=False, tl='r', key=None):
    """Capacitor hanging from ytop to GND."""
    c = C(ref, val, x, ytop + 3.81, dnp=dnp, tl=tl, key=key)
    gnd(c.p('2'))
    return c


BOXES = {}
BOXSPEC = []
ROW1, ROW1B, ROW2 = 17.78, 133.35, 140.97


def box_geom(name, pad=3.81):
    x0, y0, x1, y1 = s.bb[name]
    x0 -= pad; y0 -= pad + 6.35; x1 += pad; y1 += pad
    return [round(x0 / 1.27) * 1.27, round(y0 / 1.27) * 1.27, round(x1 / 1.27) * 1.27, round(y1 / 1.27) * 1.27]


def box(name, title, color, **kw):
    """defer drawing until the blocks have been placed"""
    s.set_block(None)
    BOXSPEC.append((name, title, color, kw))


def draw_box(name, title, color, top=None, bottom=None, right=None, left=None):
    x0, y0, x1, y1 = box_geom(name)
    if top is not None: y0 = top
    if bottom is not None: y1 = bottom
    if right is not None: x1 = right
    if left is not None: x0 = left
    BOXES[name] = (x0, y0, x1, y1)
    s.set_block(None)
    s.rect(x0, y0, x1, y1, color=color, width=0.35, dash='dash')
    s.text(title, x0 + 2.54, y0 + 1.6, size=2.54, bold=True, color=color)
    return (x0, y0, x1, y1)


BOXCOL = {
    'pwr': (160, 0, 0), 'bridge': (90, 0, 160), 'gnss': (0, 90, 170),
    'pps': (200, 40, 0), '10m': (0, 120, 0), 'pd': (0, 120, 140),
}

# ======================================================================
# USB-C input and power
# ======================================================================
s.set_block('pwr')
ox, oy = 33.02, 55.88
J1 = s.sym(f'{LIB}:USB_C_Receptacle_USB2.0_16P_CC', 'J1', 'USB-C (5 V sink)', ox, oy, fp=meta('USB-C')[1],
           props=meta('USB-C')[0], ref_at=(ox - 10.16, oy - 21.59), val_at=(ox - 10.16, oy - 19.812),
           ref_just='left', val_just='left')
vbus = J1.p('A4')
# D+/D- pairs
W(J1.p('A7'), J1.p('B7'))
W(J1.p('A6'), J1.p('B6'))
U1 = s.sym('Power_Protection:USBLC6-2SC6', 'U1', 'USBLC6-2SC6', ox + 33.02, J1.p('B7')[1], fp=meta('USBLC6-2SC6')[1],
           props=meta('USBLC6-2SC6')[0], ref_at=(ox + 36.83, J1.p('B7')[1] - 6.35), val_at=(ox + 36.83, J1.p('B7')[1] - 4.572),
           ref_just='left', val_just='left')
# U1 pin1 (I/O1 left) y = U1.y ; pin3 (I/O2 left) y = U1.y+2.54
dm_y, dp_y = J1.p('B7')[1], J1.p('A6')[1]
# route D- (B7 row) and D+ (A6 row) straight to the ESD part
W(J1.p('B7'), U1.p('1'))
W(J1.p('A6'), U1.p('3'))
W(U1.p('6'), (U1.p('6')[0] + 5.08, U1.p('6')[1]))
lab('USB_D-', (U1.p('6')[0] + 5.08, U1.p('6')[1]), 0, 'USB')
W(U1.p('4'), (U1.p('4')[0] + 5.08, U1.p('4')[1]))
lab('USB_D+', (U1.p('4')[0] + 5.08, U1.p('4')[1]), 0, 'USB')
gnd(U1.p('2'))
for nc in ('A8', 'B8'):
    s.nc(J1.p(nc))
# CC pull-downs (bottom of connector)
cc1, cc2 = J1.p('A5'), J1.p('B5')
r1 = R('R1', '5.1k', cc1[0], cc1[1] + 5.08)
r2 = R('R2', '5.1k', cc2[0] + 7.62, cc2[1] + 5.08)
W(cc1, r1.p('1'))
W(cc2, (cc2[0], cc2[1] + 1.27), (r2.p('1')[0], cc2[1] + 1.27), r2.p('1'))
gnd(r1.p('2')); gnd(r2.p('2'))
# GND + shield
gpt = J1.p('A1'); sh = J1.p('S1')
W(sh, (sh[0], sh[1] + 2.54), (gpt[0], gpt[1] + 2.54))
W(gpt, (gpt[0], gpt[1] + 2.54))
gnd((gpt[0], gpt[1] + 2.54))
s.junction(gpt[0], gpt[1] + 2.54)
# VBUS rail -> +5V
rail_y = vbus[1] - 7.62
W(vbus, (vbus[0] + 2.54, vbus[1]), (vbus[0] + 2.54, rail_y))
x5 = vbus[0] + 2.54
pwr('+5V', (x5, rail_y))
s.flag(x5 - 5.08, rail_y)
W((x5 - 5.08, rail_y), (x5, rail_y))
# ESD VBUS pin
W(U1.p('5'), (U1.p('5')[0], vbus[1]), (x5, vbus[1]))
s.junction(x5, vbus[1])
s.flag(sh[0] - 5.08, gpt[1] + 2.54)
W((sh[0] - 5.08, gpt[1] + 2.54), (sh[0], gpt[1] + 2.54))
# LDO
lx, ly = U1.p('5')[0] + 33.02, vbus[1] + 2.54  # U2 centre
U2 = s.sym('Regulator_Linear:AP2112K-3.3', 'U2', 'AP2112K-3.3', lx, ly, fp=meta('AP2112K-3.3')[1],
           props=meta('AP2112K-3.3')[0], ref_at=(lx, ly - 7.62), val_at=(lx, ly - 5.842), ref_just='', val_just='')
vin, en, vout = U2.p('1'), U2.p('3'), U2.p('5')
W((U1.p('5')[0], vbus[1]), (vin[0] - 10.16, vbus[1]))  # VBUS continues to LDO
s.junction(U1.p('5')[0], vbus[1])
W((vin[0] - 10.16, vbus[1]), vin)
W((vin[0] - 2.54, vin[1]), (vin[0] - 2.54, en[1]), en)
s.junction(vin[0] - 2.54, vin[1])
c1 = cap_down('C1', '10uF', vin[0] - 10.16, vbus[1], tl='l')
s.junction(vin[0] - 10.16, vbus[1])
gnd(U2.p('2'))
c2 = cap_down('C2', '10uF', vout[0] + 5.08, vout[1])
c3 = cap_down('C3', '100nF', vout[0] + 15.24, vout[1])
s.junction(vout[0] + 5.08, vout[1]); s.junction(vout[0] + 15.24, vout[1])
p33 = (vout[0] + 25.4, vout[1])
W(vout, (p33[0] + 17.78, p33[1]))
pwr('+3V3', p33); s.junction(*p33)
TP('TP2', '+3V3', (p33[0] + 7.62, p33[1])); s.junction(p33[0] + 7.62, p33[1])
# power LED
xl3 = p33[0] + 17.78
r3 = R('R3', '1k', xl3, p33[1] + 2.54)
d1 = LED('D1', 'KT-0805G', xl3, r3.p('2')[1] + 3.81, 'KT-0805G')
s.text('3V3 power', xl3 + 5.08, r3.p('2')[1] + 7.112, size=1.0, italic=True)
gnd(d1.p('1'))
TP('TP1', '+5V', (x5 + 7.62, rail_y))
W((x5, rail_y), (x5 + 7.62, rail_y))
# ground test points
tpg = (vin[0] + 2.54, ly + 17.78)
for i, ref in enumerate(('TP3', 'TP4')):
    p = (tpg[0] + i * 10.16, tpg[1]); TP(ref, 'GND', p); gnd(p)
box('pwr', 'USB-C POWER / 3V3 LDO', BOXCOL['pwr'])

# ======================================================================
# GNSS: ZED-F9T-10B
# ======================================================================
s.set_block('gnss')
gx, gy = 391.16, 81.28
U5 = s.sym(f'{LIB}:ZED-F9T-10B', 'U5', 'ZED-F9T-10B', gx, gy, fp=meta('ZED-F9T-10B')[1], props=meta('ZED-F9T-10B')[0],
           ref_at=(gx - 17.78, gy - 36.83), val_at=(gx + 2.54, gy + 38.1), ref_just='left', val_just='left')
xl = U5.p('2')[0]
y_rf = U5.p('2')[1]; y_off = U5.p('5')[1]; y_b = U5.p('7')[1]; y_sh = U5.p('6')[1]
x_n1 = xl - 50.8
# RF line: SMA -> ESD -> bias tee tap -> RF_IN
x_esd = x_n1 - 20.32
J2 = SMA('J2', 'ANT', (x_esd - 7.62, y_rf), left=True)
W((x_esd - 7.62, y_rf), U5.p('2'))
d4 = s.sym('Device:D_TVS', 'D2', 'PESD0402-140', x_esd, y_rf + 3.81, rot=90, fp=meta('PESD0402-140')[1],
           props=meta('PESD0402-140')[0], ref_at=(x_esd + 2.032, y_rf + 3.81 - 1.016), val_at=(x_esd + 2.032, y_rf + 3.81 + 1.27),
           ref_just='left', val_just='left')
gnd(d4.p('1'))
s.junction(x_esd, y_rf); s.junction(x_n1, y_rf)
l1 = Lind('L1', '47nH', x_n1, y_rf + 3.81)
W(l1.p('2'), (x_n1, y_b))
c12 = cap_down('C11', '100nF', x_n1, y_b, tl='l')
jp2 = s.sym('Jumper:Jumper_2_Open', 'JP2', 'ANT BIAS', x_n1 + 10.16, y_b, fp=meta('HDR2')[1], props=meta('HDR2')[0],
            ref_at=(x_n1 + 10.16, y_b - 5.334), val_at=(x_n1 + 10.16, y_b - 3.556), ref_just='', val_just='')
W((x_n1, y_b), jp2.p('1'))
s.junction(x_n1, y_b)
x_sense = x_n1 + 17.78
W(jp2.p('2'), (x_sense, y_b))
r10 = R('R8', '10R', x_n1 + 22.86, y_b, rot=90, key='10R 1206', tl='up')
W((x_sense, y_b), r10.p('1'))
q2 = s.sym('Device:Q_PMOS_GSD', 'Q2', 'AO3401A', xl - 17.78, y_b - 2.54, rot=270, mirror='y', fp=meta('AO3401A')[1],
           props=meta('AO3401A')[0], ref_at=(xl - 17.78 - 5.08, y_b - 2.54 - 6.35), val_at=(xl - 17.78 - 5.08, y_b - 2.54 - 4.572),
           ref_just='right', val_just='right')
W(r10.p('2'), q2.p('3'))
W(q2.p('2'), U5.p('7'))
gate = q2.p('1')
W(gate, (gate[0], y_off), U5.p('5'))
r11 = R('R9', '100k', xl - 7.62, y_off + 2.54)
gnd(r11.p('2'))
s.junction(xl - 7.62, y_off)
r12 = R('R10', '1k', x_sense, y_b + 5.08)
s.junction(x_sense, y_b)
W((x_sense, y_b), r12.p('1'))
W(r12.p('2'), (x_sense, U5.p('6')[1]), U5.p('6'))
s.nc(U5.p('4'))
s.text('JP2: fit only when this board is the\nsole DC source for the antenna (note 2)', x_n1 - 7.62, y_sh + 7.62, size=1.27, italic=True)
for n in ('26', '27', '39', '40', '19', '47', '52'):
    s.nc(U5.p(n))
# supplies
y_r = gy - 50.8
vcc, vb = U5.p('33'), U5.p('36')
W(vcc, (vcc[0], y_r)); W(vb, (vb[0], y_r))
W((gx - 33.02, y_r), (vb[0], y_r))
s.junction(vcc[0], y_r)
pwr('+3V3', (vb[0], y_r))
cap_down('C8', '10uF', gx - 33.02, y_r)
cap_down('C9', '1uF', gx - 22.86, y_r)
cap_down('C10', '100nF', gx - 12.7, y_r)
s.junction(gx - 22.86, y_r); s.junction(gx - 12.7, y_r)
gnd(U5.p('48'))
gnd(U5.p('38'))
# host side
xr = U5.p('42')[0]
W(U5.p('42'), (xr + 7.62, U5.p('42')[1])); lab('GNSS_TXD', (xr + 7.62, U5.p('42')[1]), 0, 'UART', 'output')
W(U5.p('43'), (xr + 7.62, U5.p('43')[1])); lab('GNSS_RXD', (xr + 7.62, U5.p('43')[1]), 0, 'UART', 'input')
W(U5.p('44'), (xr + 7.62, U5.p('44')[1])); lab('I2C_SDA', (xr + 7.62, U5.p('44')[1]), 0, 'I2C')
W(U5.p('45'), (xr + 7.62, U5.p('45')[1])); lab('I2C_SCL', (xr + 7.62, U5.p('45')[1]), 0, 'I2C', 'input')
yr = U5.p('49')[1]
W(U5.p('49'), (xr + 12.7, yr)); lab('GNSS_RESET_N', (xr + 12.7, yr), 0, 'CTRL', 'input')
TP('TP9', 'RESET_N', (xr + 5.08, yr)); s.junction(xr + 5.08, yr)
ysb = U5.p('50')[1]
W(U5.p('50'), (xr + 5.08, ysb)); TP('TP10', 'SAFEBOOT_N', (xr + 5.08, ysb))
W(U5.p('51'), (xr + 7.62, U5.p('51')[1])); lab('GNSS_EXTINT', (xr + 7.62, U5.p('51')[1]), 0, 'PD', 'input')
ytp = U5.p('53')[1]
r13 = R('R11', '33R', xr + 5.08, ytp, rot=90)
W(U5.p('53'), r13.p('1')); W(r13.p('2'), (xr + 12.7, ytp)); lab('GNSS_PPS', (xr + 12.7, ytp), 0, 'PPS', 'output')
ytp2 = U5.p('54')[1]
r14 = R('R12', '33R', xr + 5.08, ytp2, rot=90)
W(U5.p('54'), r14.p('1')); W(r14.p('2'), (xr + 12.7, ytp2)); lab('GNSS_10M', (xr + 12.7, ytp2), 0, '10M', 'output')
box('gnss', 'GNSS TIMING RECEIVER (ZED-F9T-10B)', BOXCOL['gnss'])

# ======================================================================
# USB bridge (MCP2221A) and threshold DAC (MCP4725)
# ======================================================================
s.set_block('bridge')
bx, by = 205.74, 66.04
U3 = s.sym('Interface_USB:MCP2221AxSL', 'U3', 'MCP2221A-I/SL', bx, by, fp=meta('MCP2221A')[1], props=meta('MCP2221A')[0],
           ref_at=(bx + 2.54, by + 17.78), val_at=(bx + 2.54, by + 19.558), ref_just='left', val_just='left')
y_t = by - 27.94
W(U3.p('1'), (bx, y_t)); W(U3.p('11'), (bx + 2.54, y_t))
W((bx, y_t), (bx + 20.32, y_t))
pwr('+3V3', (bx, y_t))
s.junction(bx + 2.54, y_t); s.junction(bx + 10.16, y_t)
cap_down('C4', '100nF', bx + 10.16, y_t)
cap_down('C5', '470nF', bx + 20.32, y_t)
gnd(U3.p('14'))
# reset pull-up
rst = U3.p('4')
W(rst, (rst[0] - 5.08, rst[1]))
r4 = R('R4', '10k', rst[0] - 5.08, rst[1] - 2.54, tl='l')
pwr('+3V3', r4.p('1'))
s.junction(rst[0] - 5.08, rst[1])
W((rst[0] - 5.08, rst[1]), r4.p('2'))
# USB data
for pn, net in (('13', 'USB_D+'), ('12', 'USB_D-')):
    p = U3.p(pn); W(p, (p[0] - 5.08, p[1])); lab(net, (p[0] - 5.08, p[1]), 180, 'USB')
# I2C / UART
for pn, net, grp, shp in (('9', 'I2C_SDA', 'I2C', 'bidirectional'), ('10', 'I2C_SCL', 'I2C', 'output'),
                          ('5', 'GNSS_TXD', 'UART', 'input'), ('6', 'GNSS_RXD', 'UART', 'output')):
    p = U3.p(pn); W(p, (p[0] + 5.08, p[1])); lab(net, (p[0] + 5.08, p[1]), 0, grp, shp)
for pn in ('2', '3', '8'):
    s.nc(U3.p(pn))
# GP2 -> solder jumper -> AO3400A open drain on GNSS RESET_N
gp2 = U3.p('7')
jp1 = s.sym('Jumper:SolderJumper_2_Open', 'JP1', 'RST EN', gp2[0] + 10.16, gp2[1], fp=meta('SJ')[1],
            ref_at=(gp2[0] + 10.16, gp2[1] - 4.572), val_at=(gp2[0] + 10.16, gp2[1] - 2.794), ref_just='', val_just='')
W(gp2, jp1.p('1'))
xg = gp2[0] + 20.32
W(jp1.p('2'), (xg, gp2[1]))
q1 = s.sym('Device:Q_NMOS_GSD', 'Q1', 'AO3400A', xg + 5.08, gp2[1], fp=meta('AO3400A')[1], props=meta('AO3400A')[0],
           ref_at=(xg + 10.16, gp2[1] + 2.032), val_at=(xg + 10.16, gp2[1] + 3.81), ref_just='left', val_just='left')
W((xg, gp2[1]), q1.p('1'))
r9 = R('R7', '100k', xg, gp2[1] + 2.54, tl='l')
s.junction(xg, gp2[1])
gnd(r9.p('2')); gnd(q1.p('2'))
dpt = q1.p('3')
W(dpt, (dpt[0] + 5.08, dpt[1])); lab('GNSS_RESET_N', (dpt[0] + 5.08, dpt[1]), 0, 'CTRL', 'output')
# I2C pull-ups (shared bus: MCP2221A host, ZED-F9T DDC 0x42, MCP4725 0x60)
px, py = bx + 40.64, by - 33.02
s.text('I2C pull-ups\n(UBX-21040375 4.9.1)', px - 2.54, py - 10.16, size=1.0, italic=True)
for i, (ref, net) in enumerate((('R5', 'I2C_SDA'), ('R6', 'I2C_SCL'))):
    x = px + i * 10.16
    r = R(ref, '3k', x, py + 2.54)
    pwr('+3V3', r.p('1'))
    W(r.p('2'), (x, py + 7.62)); lab(net, (x, py + 7.62), 270, 'I2C')
# DAC
dx, dy = bx + 7.62, by + 45.72
U4 = s.sym('Analog_DAC:MCP4725xxx-xCH', 'U4', 'MCP4725A0T-E/CH', dx, dy, fp=meta('MCP4725A0')[1], props=meta('MCP4725A0')[0],
           ref_at=(dx + 2.54, dy + 10.16), val_at=(dx + 2.54, dy + 11.938), ref_just='left', val_just='left')
y_d = dy - 15.24
W(U4.p('3'), (dx, y_d)); W((dx, y_d), (dx + 17.78, y_d))
pwr('+3V3', (dx, y_d))
cap_down('C6', '100nF', dx + 7.62, y_d); cap_down('C7', '10uF', dx + 17.78, y_d)
s.junction(dx + 7.62, y_d)
gnd(U4.p('2'))
for pn, net, shp in (('4', 'I2C_SDA', 'bidirectional'), ('5', 'I2C_SCL', 'input')):
    p = U4.p(pn); W(p, (p[0] - 5.08, p[1])); lab(net, (p[0] - 5.08, p[1]), 180, 'I2C', shp)
a0 = U4.p('6'); W(a0, (a0[0] - 2.54, a0[1])); gnd((a0[0] - 2.54, a0[1]))
vo = U4.p('1'); W(vo, (vo[0] + 7.62, vo[1])); lab('DAC_OUT', (vo[0] + 7.62, vo[1]), 0, 'PD', 'output')
box('bridge', 'USB BRIDGE & THRESHOLD DAC', BOXCOL['bridge'])


# ======================================================================
# logic-cell helpers
# ======================================================================
def ahct(ref, cref, ax, ay, cval='100nF'):
    """SN74AHCT1G125 at 5 V, /OE tied low, local 100 nF."""
    u = s.sym(f'{LIB}:74AHCT1G125_OEB', ref, 'SN74AHCT1G125', ax, ay, fp=meta('AHCT1G125')[1], props=meta('AHCT1G125')[0],
              ref_at=(ax + 2.54, ay + 6.858), val_at=(ax + 2.54, ay + 8.636), ref_just='left', val_just='left')
    v = u.p('5'); yr = ay - 15.24
    W(v, (v[0], yr), (v[0] + 10.16, yr)); pwr('+5V', (v[0], yr))
    cap_down(cref, cval, v[0] + 10.16, yr)
    g, oe = u.p('3'), u.p('1')
    W(g, (g[0], g[1] + 2.54)); W(oe, (oe[0], oe[1] + 2.54), (g[0], g[1] + 2.54))
    gnd((g[0], g[1] + 2.54))
    return u


def lvc17(ref, cref, ax, ay):
    """SN74LVC1G17 Schmitt buffer at 3.3 V with local 100 nF."""
    u = s.sym('74xGxx:74LVC1G17', ref, 'SN74LVC1G17', ax, ay, fp=meta('LVC1G17')[1], props=meta('LVC1G17')[0],
              ref_at=(ax + 2.54, ay + 6.858), val_at=(ax + 2.54, ay + 8.636), ref_just='left', val_just='left')
    v = u.p('5'); yr = ay - 15.24
    W(v, (v[0], yr), (v[0] + 10.16, yr)); pwr('+3V3', (v[0], yr))
    cap_down(cref, '100nF', v[0] + 10.16, yr)
    gnd(u.p('3'))
    return u


def out_chain(rref, y_pin, x_pin, jref, name, rval='33R', length=7.62):
    """series resistor from an output pin to an edge SMA on the right."""
    r = R(rref, rval, x_pin + 5.08, y_pin, rot=90)
    W((x_pin, y_pin), r.p('1'))
    end = (r.p('2')[0] + length, y_pin)
    W(r.p('2'), end)
    return SMA(jref, name, end)


# ======================================================================
# PPS distribution (A1)
# ======================================================================
s.set_block('pps')
ux6, uy6 = 48.26, 167.64
lab('GNSS_PPS', (ux6 - 17.78, uy6), 180, 'PPS', 'input')
U6 = lvc17('U6', 'C12', ux6, uy6)
W((ux6 - 17.78, uy6), U6.p('2'))
xs = U6.p('4')[0] + 7.62
W(U6.p('4'), (xs, uy6))
TP('TP5', 'PPS_3V3', (U6.p('4')[0] + 2.54, uy6)); s.junction(U6.p('4')[0] + 2.54, uy6)
pitch = 38.1
cells = [('U7', 'C13', 'R13', 'J3', 'PPS_TICC_A'), ('U8', 'C14', 'R14', 'J4', 'PPS_DUT'),
         ('U9', 'C15', 'R15', 'J5', 'PPS_AUX'), ('U10', 'C16', None, None, None)]
for i, (u, c, r, j, nm) in enumerate(cells):
    ay = uy6 + i * pitch; ax = xs + 20.32
    ui = ahct(u, c, ax, ay)
    W((xs, ay), ui.p('2'))
    if i < 3: s.junction(xs, ay)
    if r:
        out_chain(r, ay, ui.p('4')[0], j, nm)
    else:
        led_cell = ui
W((xs, uy6), (xs, uy6 + 3 * pitch))
# reference LED cell: 470R 1% || 47 pF -> YLED1206G (same LED, resistor and speed-up cap as the StratumZero display)
y0 = uy6 + 3 * pitch; yp = led_cell.p('4')
na = (yp[0] + 5.08, y0)
W(yp, na)
r18 = R('R16', '470R 1%', na[0] + 7.62, y0, rot=90, tl='down')
W(na, r18.p('1'))
nb = (r18.p('2')[0] + 2.54, y0)
W(r18.p('2'), nb)
c18 = C('C17', '47pF', na[0] + 7.62, y0 - 7.62, rot=90, tl='up')
W(na, (na[0], y0 - 7.62), c18.p('1')); W(c18.p('2'), (nb[0], y0 - 7.62), nb)
s.junction(*na); s.junction(*nb)
W(nb, (nb[0] + 7.62, y0))
d5 = LED('D3', 'YLED1206G', nb[0] + 7.62, y0 + 3.81, 'YLED1206G')
s.text('reference LED (same LED, 470R 1% and\n47 pF as the StratumZero display)', nb[0] + 12.7, y0 + 7.112, size=1.0, italic=True)
gnd(d5.p('1'))
# PPS status LED (small, 0805) from the same buffer
yb = y0 + 15.24
W(na, (na[0], yb))
r19 = R('R17', '1k', na[0] + 7.62, yb, rot=90, tl='down')
W((na[0], yb), r19.p('1'))
W(r19.p('2'), (d5.p('2')[0] + 15.24, yb))
d6 = LED('D4', 'KT-0805G', d5.p('2')[0] + 15.24, yb + 3.81, 'KT-0805G')
s.text('PPS status', d5.p('2')[0] + 20.32, yb + 7.112, size=1.0, italic=True)
gnd(d6.p('1'))
box('pps', 'PPS DISTRIBUTION (A1)', BOXCOL['pps'])

# ======================================================================
# 10 MHz: GNSS TIMEPULSE2 out, external 10 MHz in -> two buffered outputs
# ======================================================================
s.set_block('10m')
tx, ty = 215.9, 167.64
lab('GNSS_10M', (tx - 22.86, ty), 180, '10M', 'input')
U11 = ahct('U11', 'C18', tx, ty)
W((tx - 22.86, ty), U11.p('2'))
out_chain('R18', ty, U11.p('4')[0], 'J6', '10M_GNSS')
# external 10 MHz input
iy = ty + 40.64
ix = tx - 22.86
J7 = SMA('J7', '10M_IN', (ix - 22.86, iy), left=True)
r21 = R('R19', '49.9R', ix - 7.62, iy + 5.08, dnp=True, tl='l')
W((ix - 22.86, iy), (ix - 7.62, iy), r21.p('1'))
s.junction(ix - 7.62, iy)
gnd(r21.p('2'))
ux12 = tx - 2.54
U12 = lvc17('U12', 'C19', ux12, iy)
U13 = lvc17('U13', 'C20', ux12, iy + 38.1)
xb = U12.p('2')[0] - 5.08
W((ix - 7.62, iy), U12.p('2'))
W((xb, iy), (xb, iy + 38.1), U13.p('2'))
s.junction(xb, iy)
# TICC reference output with a 6 dB pi-pad footprint (fitted 0R / DNP shunts by default)
y12 = iy; x12 = U12.p('4')[0]
TP('TP6', '10M_REF', (x12 + 2.54, y12)); s.junction(x12 + 2.54, y12)
r22 = R('R20', '33R', x12 + 10.16, y12, rot=90, tl='down')
W((x12, y12), r22.p('1'))
pa = (r22.p('2')[0] + 7.62, y12)
W(r22.p('2'), pa)
r23 = R('R21', '150R', pa[0], y12 + 5.08, dnp=True); W(pa, r23.p('1')); gnd(r23.p('2')); s.junction(*pa)
r24 = R('R22', '0R', pa[0] + 12.7, y12, rot=90, key='0R', tl='up')
W(pa, r24.p('1'))
pb = (r24.p('2')[0] + 10.16, y12)
W(r24.p('2'), pb)
r25 = R('R23', '150R', pb[0], y12 + 5.08, dnp=True); W(pb, r25.p('1')); gnd(r25.p('2')); s.junction(*pb)
W(pb, (pb[0] + 10.16, y12))
SMA('J8', 'TICC_REF', (pb[0] + 10.16, y12))
s.text('6 dB pi pad option: R21 = R23 = 150R, R22 = 37.4R.\nDefault: R22 = 0R, shunts DNP (3.3 V CMOS).', pa[0] - 5.08, y12 + 13.97, size=1.27, italic=True)
out_chain('R24', iy + 38.1, U13.p('4')[0], 'J9', '10M_AUX')
box('10m', '10 MHz', BOXCOL['10m'])

# ======================================================================
# Photodiode comparator (A2)
# ======================================================================
s.set_block('pd')
cx, cy = 370.84, 187.96
U17 = s.sym('Comparator:TLV3501AIDBV', 'U17', 'TLV3501AIDBVR', cx, cy, fp=meta('TLV3501')[1], props=meta('TLV3501')[0],
            ref_at=(cx + 2.54, cy + 6.35), val_at=(cx + 2.54, cy + 8.128), ref_just='left', val_just='left')
pin_p, pin_n, vpp, vmm, sd, outp = U17.p('3'), U17.p('1'), U17.p('4'), U17.p('2'), U17.p('6'), U17.p('5')
# supply and decoupling (0.1 uF + >= 2.2 uF per TLV3501 data sheet Fig. 16)
yr = cy - 17.78
W(vpp, (vpp[0], yr), (vpp[0] + 17.78, yr)); pwr('+5V', (vpp[0], yr))
cap_down('C21', '100nF', vpp[0] + 7.62, yr); cap_down('C22', '4.7uF', vpp[0] + 17.78, yr)
s.junction(vpp[0] + 7.62, yr)
W(vmm, (vmm[0], vmm[1] + 2.54), (sd[0], vmm[1] + 2.54)); W(sd, (sd[0], sd[1] + 2.54))
gnd((vmm[0], vmm[1] + 2.54))
# photodiode input: SMA -> 49.9R termination (fitted) -> 49.9R series -> +IN, 22k hysteresis feedback from OUT
y_pd = cy - 22.86
x_p = pin_p[0] - 7.62
r28 = R('R26', '49.9R', x_p - 10.16, y_pd, rot=90, tl='up')
W(r28.p('2'), (x_p, y_pd), (x_p, pin_p[1]), pin_p)
x_t = r28.p('1')[0] - 10.16
W((x_t, y_pd), r28.p('1'))
r27 = R('R25', '49.9R', x_t, y_pd + 5.08, tl='l'); W((x_t, y_pd), r27.p('1')); gnd(r27.p('2')); s.junction(x_t, y_pd)
SMA('J10', 'PD_IN', (x_t - 12.7, y_pd), left=True)
W((x_t - 12.7, y_pd), (x_t, y_pd))
x_o = outp[0] + 25.4
y_fb = cy - 35.56
r29 = R('R27', '22k', (x_p + x_o) / 2, y_fb, rot=90, tl='up')
W((x_p, y_pd), (x_p, y_fb), r29.p('1')); W(r29.p('2'), (x_o, y_fb), (x_o, cy))
s.junction(x_p, y_pd)
W(outp, (x_o, cy))
s.junction(x_o, cy)
TP('TP7', 'PD_CMP', (outp[0] + 5.08, cy)); s.junction(outp[0] + 5.08, cy)
# threshold: DAC_OUT -> 56k / 10k (0 ... 0.50 V) with 100 nF filter
y_th = pin_n[1]
x_th = pin_n[0] - 10.16
W((x_th, y_th), pin_n)
c24 = cap_down('C23', '100nF', x_th, y_th)
r31 = R('R29', '10k', x_th - 7.62, y_th + 2.54, tl='l'); gnd(r31.p('2'))
xn = x_th - 7.62
W((xn, y_th), (x_th, y_th))
s.junction(x_th, y_th); s.junction(xn, y_th)
TP('TP8', 'THRESH', (xn - 5.08, y_th), tl='l'); s.junction(xn - 5.08, y_th)
r30 = R('R28', '56k', xn - 12.7, y_th, rot=90, tl='down')
W(r30.p('2'), (xn, y_th))
W(r30.p('1'), (r30.p('1')[0] - 5.08, y_th)); lab('DAC_OUT', (r30.p('1')[0] - 5.08, y_th), 180, 'PD', 'input')
# fan-out: 2 x AHCT (5 V, 33R) and 1 x LVC1G17 (3.3 V) to EXTINT
xb2 = x_o + 7.62
W((x_o, cy), (xb2, cy))
bx0 = xb2 + 20.32
U14 = ahct('U14', 'C24', bx0, cy)
W((xb2, cy), U14.p('2'))
out_chain('R30', cy, U14.p('4')[0], 'J11', 'PD_TICC_B')
U15 = ahct('U15', 'C25', bx0, cy + 38.1)
W((xb2, cy + 38.1), U15.p('2'))
out_chain('R31', cy + 38.1, U15.p('4')[0], 'J12', 'PD_DUT')
U16 = lvc17('U16', 'C26', bx0 - 2.54, cy + 76.2)
W((xb2, cy + 76.2), U16.p('2'))
W((xb2, cy), (xb2, cy + 76.2))
s.junction(xb2, cy); s.junction(xb2, cy + 38.1)
r34 = R('R32', '33R', U16.p('4')[0] + 5.08, cy + 76.2, rot=90)
W(U16.p('4'), r34.p('1')); W(r34.p('2'), (r34.p('2')[0] + 5.08, cy + 76.2))
lab('GNSS_EXTINT', (r34.p('2')[0] + 5.08, cy + 76.2), 0, 'PD', 'output')
box('pd', 'PHOTODIODE COMPARATOR (A2)', BOXCOL['pd'])

def extras(col4_x0, col4_top, notes_x0, notes_top, notes_x1, row1_bottom, row2_top, row2_bottom):
    # connector summary
    CONN = [
        ('J1', 'USB-C', 'USB 2.0 FS data + 5 V sink', 'PC: MCP2221A CDC UART + HID I2C'),
        ('J2', 'ANT', 'RF 50 ohm, opt. 3.3 V bias (JP2)', 'L1/L5 multi-band timing antenna'),
        ('J3', 'PPS_TICC_A', '5 V CMOS, 33 R series', 'TAPR TICC channel A (reference)'),
        ('J4', 'PPS_DUT', '5 V CMOS, 33 R series', 'StratumZero J6 (TRIG IN)'),
        ('J5', 'PPS_AUX', '5 V CMOS, 33 R series', 'oscilloscope / spare'),
        ('J6', '10M_GNSS', '5 V CMOS, 33 R, +/-4 ns jitter', 'monitor only (not the TICC ref)'),
        ('J7', '10M_IN', '3.3 V CMOS input, 49.9 R DNP', 'TM3000A 10 MHz (SMB to SMA)'),
        ('J8', 'TICC_REF', '3.3 V CMOS, 33 R, 6 dB pad option', 'TICC 10 MHz reference input'),
        ('J9', '10M_AUX', '3.3 V CMOS, 33 R series', 'scope / counter reference'),
        ('J10', 'PD_IN', 'analog, 49.9 R termination fitted', 'Thorlabs DET10A2 (50 ohm out)'),
        ('J11', 'PD_TICC_B', '5 V CMOS, 33 R series', 'TAPR TICC channel B'),
        ('J12', 'PD_DUT', '5 V CMOS, 33 R series', 'StratumZero TRIG IN (optical loop)'),
    ]
    s.set_block('conn')
    nx, ny = col4_x0 + 3.81, col4_top + 12.7
    for k, (r, sig, lvl, use) in enumerate(CONN):
        y = ny + k * 7.62
        s.text(r, nx, y, size=1.27, bold=True); s.text(sig, nx + 7.62, y, size=1.27, bold=True)
        s.text(lvl, nx + 7.62, y + 2.286, size=1.0)
        s.text('-> ' + use, nx + 7.62, y + 4.064, size=1.0, italic=True)
    yend = ny + len(CONN) * 7.62
    s.track(nx, ny); s.track(584.2 - 3.81, yend)
    cb = draw_box('conn', 'CONNECTORS', (60, 60, 60), left=col4_x0, top=col4_top, right=584.2 - 2.54, bottom=row1_bottom)
    # test point summary
    TPS = [('TP1', '+5V', 'USB VBUS rail'), ('TP2', '+3V3', 'LDO output'), ('TP3, TP4', 'GND', 'probe ground'),
           ('TP5', 'PPS_3V3', 'Schmitt-buffered GNSS PPS (star node)'), ('TP6', '10M_REF', 'buffered external 10 MHz'),
           ('TP7', 'PD_CMP', 'TLV3501 output (5 V)'), ('TP8', 'THRESH', 'comparator threshold, 0-0.5 V'),
           ('TP9', 'RESET_N', 'ZED-F9T reset (low >= 100 ms)'), ('TP10', 'SAFEBOOT_N', 'low at power-up = safeboot')]
    s.set_block('tps')
    tx0, ty0 = col4_x0 + 3.81, row2_top + 12.7
    for k, (r, n, d) in enumerate(TPS):
        y = ty0 + k * 5.08
        s.text(r, tx0, y, size=1.27, bold=True); s.text(n, tx0 + 15.24, y, size=1.27)
        s.text(d, tx0 + 15.24, y + 2.032, size=1.0, italic=True)
    s.track(tx0, ty0); s.track(cb[2] - 3.81, ty0 + len(TPS) * 5.08)
    tb = draw_box('tps', 'TEST POINTS', (60, 60, 60), left=col4_x0, right=cb[2], top=row2_top)
    # mounting holes
    s.set_block('mech')
    hy = tb[3] + 7.62 + 6.35 + 6.35
    for k in range(4):
        x = col4_x0 + 7.62 + k * 17.78
        s.sym('Mechanical:MountingHole', f'H{k + 1}', 'M3', x, hy, fp=meta('HOLE')[1],
              ref_at=(x + 3.81, hy - 0.762), val_at=(x + 3.81, hy + 1.016), ref_just='left', val_just='left')
    s.track(col4_x0 + 3.81, hy - 4); s.track(cb[2] - 3.81, hy + 4)
    draw_box('mech', 'MECHANICAL', (60, 60, 60), left=col4_x0, right=cb[2])
    # notes
    NOTES = [
        '1. Power: USB-C 5 V sink only (Rd 5.1k on CC1/CC2, <= 500 mA). U2 (3V3) supplies the ZED-F9T, the LVC1G17 buffers, MCP2221A and MCP4725; VBUS (5 V) supplies the AHCT buffers and the TLV3501.',
        '2. Antenna bias: JP2 is open by default. Fit the shunt only when this fixture is the ONLY DC source on the antenna (one bias source per antenna, validation/adapter-boards.md A5).',
        '    Bias path: VCC_RF -> Q2 (on unless ANT_OFF drives high) -> R8 10R short-circuit limit -> L1 47 nH (> 500 ohm, 1-1.8 GHz). R10 feeds ANT_SHORT_N; ANT_DETECT (open detect) is not used.',
        '3. ZED-F9T-10B receives L1 + L5/E5a/B2a: use an L1/L5 antenna. V_BCKP is tied to VCC (no backup cell, cold start at power-up). D_SEL open = UART1 + I2C. USB unused (V_USB to GND).',
        '4. Configure TIMEPULSE = 1 PPS (rising edge on the second) and TIMEPULSE2 = 10 MHz with CFG-TP-*, saved to flash. TIMEPULSE2 shares a pin with SAFEBOOT_N (1k inside): never pull it at reset.',
        '5. JP1 (open) links MCP2221A GP2 to the reset FET Q1. Set GP2 = GPIO output, power-up value 0, with the Microchip utility BEFORE closing JP1 (factory GP2 = USBCFG would hold RESET_N low).',
        '6. Threshold V_TH = V_DAC x 10k / 66k = 0 ... 0.500 V (0.12 mV per LSB, MCP4725 referenced to 3V3); store the power-up code in the MCP4725 EEPROM. Hysteresis ~ 6 mV + 5 V x 75 R / 22k ~ 23 mV.',
        '7. 5 V outputs are 33 R series-terminated for high-impedance (1 Mohm) loads: do not terminate them in 50 ohm. Keep the PPS star (TP5 node to U7-U10) equal length. I2C addresses: MCP4725 0x60, ZED-F9T 0x42.',
        '8. TICC_REF default (R22 = 0R, R21/R23 DNP) suits a high-impedance REF input. For a 50 ohm input change R20 to 75R (keeps U12 <= 24 mA) and fit the pad (~ +1.5 dBm; ~ +7.5 dBm without the pad).',
    ]
    s.set_block('notes')
    for k, t in enumerate(NOTES):
        s.text(t, notes_x0 + 3.81, notes_top + 11.43 + k * 4.445, size=1.524)
    s.track(notes_x0 + 3.81, notes_top + 10.16); s.track(notes_x1 - 3.81, notes_top + 11.43 + len(NOTES) * 4.445)
    draw_box('notes', 'NOTES', (60, 60, 60), left=notes_x0, top=notes_top, right=notes_x1)

# ======================================================================
# output: schematic, project library, lib tables, project file
# ======================================================================
import json, copy
from schlib import dumps
from sexp import q as _q
# ---------------- placement
GAP = 7.62
def place(name, X0, Y0):
    x0, y0, x1, y1 = box_geom(name)
    dx = round((X0 - x0) / 2.54) * 2.54; dy = round((Y0 - y0) / 2.54) * 2.54
    s.translate(name, dx, dy)
COLS = [('pwr', 'pps'), ('bridge', '10m'), ('gnss', 'pd')]
x = 15.24; rights = []; bottoms = []; lefts = []
for col in COLS:
    w = max(box_geom(n)[2] - box_geom(n)[0] for n in col)
    y = 17.78
    for n in col:
        place(n, x, y)
        g = box_geom(n)
        y = g[3] + GAP
    lefts.append(x); rights.append(round((x + w) / 1.27) * 1.27); bottoms.append(y - GAP)
    x = round((x + w + GAP) / 1.27) * 1.27
spec = {n: (t, c, kw) for n, t, c, kw in BOXSPEC}
for k, col in enumerate(COLS):
    for n in col:
        t, c, kw = spec[n]
        draw_box(n, t, c, left=lefts[k], right=rights[k])
extras(x, 17.78, 15.24, max(bottoms) + GAP, 584.2 - 2.54, BOXES['gnss'][3], BOXES['pd'][1], BOXES['pd'][3])
from lint import auto_junctions
AJ = auto_junctions(s)
s.write(OUT, rev='A (draft)', company='StratumZero', comments=('ZED-F9T-10B timing ref, PPS/10 MHz fan-out (A1), PD input (A2)', 'Schematic only, no PCB yet. Source: tools/hardware/reffix/', 'See README.md and validation/calibration-strategy.md s.4'))
print('auto junctions', len(AJ))
pdir = os.path.dirname(os.path.abspath(OUT))
lib = ['kicad_symbol_lib', ['version', '20241209'], ['generator', '"reffix_schematic"'], ['generator_version', '"1.0"']]
for name in sorted(custom):
    sy = copy.deepcopy(custom[name])
    if name in ('+3V3', '+5V'):
        pass
    lib.append(sy)
open(os.path.join(pdir, 'RefFix.kicad_sym'), 'w').write(dumps(lib) + '\n')
open(os.path.join(pdir, 'sym-lib-table'), 'w').write(
    '(sym_lib_table\n  (version 7)\n  (lib (name "RefFix") (type "KiCad") (uri "${KIPRJMOD}/RefFix.kicad_sym") (options "") (descr "Reference fixture project symbols"))\n)\n')
open(os.path.join(pdir, 'fp-lib-table'), 'w').write(
    '(fp_lib_table\n  (version 7)\n  (lib (name "RefFix") (type "KiCad") (uri "${KIPRJMOD}/RefFix.pretty") (options "") (descr "Reference fixture project footprints"))\n)\n')
def rgba(c): return f'rgb({c[0]}, {c[1]}, {c[2]})'
net_colors = {n: rgba(COL[g]) for n, g in NETCOL.items() if g}
pro = {
    'board': {'design_settings': {}},
    'boards': [],
    'cvpcb': {'equivalence_files': []},
    'libraries': {'pinned_footprint_libs': [], 'pinned_symbol_libs': []},
    'meta': {'filename': 'reffix.kicad_pro', 'version': 3},
    'net_settings': {
        'classes': [{'bus_width': 12, 'clearance': 0.2, 'diff_pair_gap': 0.25, 'diff_pair_via_gap': 0.25, 'diff_pair_width': 0.2,
                     'line_style': 0, 'microvia_diameter': 0.3, 'microvia_drill': 0.1, 'name': 'Default',
                     'pcb_color': 'rgba(0, 0, 0, 0.000)', 'priority': -1, 'schematic_color': 'rgba(0, 0, 0, 0.000)',
                     'track_width': 0.2, 'via_diameter': 0.6, 'via_drill': 0.3, 'wire_width': 6}],
        'meta': {'version': 5}, 'net_colors': net_colors, 'netclass_assignments': None, 'netclass_patterns': []},
    'pcbnew': {'last_paths': {}, 'page_layout_descr_file': ''},
    'schematic': {'legacy_lib_dir': '', 'legacy_lib_list': [],
                  'top_level_sheets': [{'filename': 'reffix.kicad_sch', 'name': 'reffix', 'uuid': '00000000-0000-0000-0000-000000000000'}]},
    'sheets': [], 'text_variables': {},
}
open(os.path.join(pdir, 'reffix.kicad_pro'), 'w').write(json.dumps(pro, indent=2) + '\n')
print('written', OUT, 'symbol checks:', SYMCHECK)
from lint import lint
for i in lint(s): print('LINT', i)

# ======================================================================
# post-processing: native KiCad format, netlist + ERC checks, PDF
# ======================================================================
def sh(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


sh('kicad-cli', 'sch', 'upgrade', OUT)
sh('kicad-cli', 'sym', 'upgrade', '--force', os.path.join(pdir, 'RefFix.kicad_sym'))
from verify import check_netlist, run_erc
errs, nets, comps = check_netlist(OUT)
print(f'netlist: {len(nets)} nets, {len(comps)} components, {len(errs)} problems')
for e in errs:
    print('  NETLIST', e)
erc = run_erc(OUT)
print(f'ERC: {len(erc)} violations')
for v in erc:
    print('  ERC', v)
if '--no-export' not in sys.argv:
    sh('kicad-cli', 'sch', 'export', 'pdf', '-o', os.path.join(pdir, 'reffix-schematic.pdf'), OUT)
    print('exported', os.path.join(pdir, 'reffix-schematic.pdf'))
sys.exit(1 if errs or erc else 0)
