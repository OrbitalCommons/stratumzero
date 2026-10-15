#!/usr/bin/env python3
"""Drawing-derived models for U6 (u-blox MAX-M10S), the Seiko ML414H-IV01E (unused) and BT1 (Q&J CR1220-2).

Not vendor CAD. Dimensions come from the MAX-M10S integration manual (UBX-20053088,
footprint table 44: 9.7 x 10.1 mm LCC, 1.1 mm pitch castellations; 2.5 mm height) and
Seiko product specification STDE-B-ML0414H-0AGIV01E (battery drawing with tabs:
D4.8 x 1.41 cell, 1.67 overall, 2.6 mm 45-degree + tab, 3.5 mm - tab with 0.2 mm step).
Label text, lot code and 2D code are illustrative. Footprint coordinates stay
authoritative; model +Y is footprint -Y (KiCad convention).
Run with ~/.cache/bp-avenv/bin/python (CadQuery).
"""
from pathlib import Path
import math, random
import cadquery as cq

D = Path(__file__).resolve().parents[2] / 'boards/gps-time-calibrator/3dmodels'
GOLD = cq.Color(.83, .69, .22)
TIN = cq.Color(.58, .59, .61)
NICKEL = cq.Color(.66, .67, .69)
WP = lambda: cq.Workplane('XY')


def box(x, y, z, at):
    return WP().box(x, y, z).translate(at)


# ---- u-blox MAX-M10S ------------------------------------------------------
def max_m10s():
    W, L, T, H = 9.7, 10.1, 0.85, 2.5          # substrate X, Y, thickness; overall height
    ys = [4.4, 3.3, 2.2, 1.1, 0.0, -1.1, -2.2, -3.3, -4.4]
    r = 0.25                                    # half-via radius
    sub = box(W, L, T, (0, 0, T / 2))
    for sx in (-1, 1):
        for y in ys:
            sub = sub.cut(WP().center(sx * W / 2, y).circle(r).extrude(T))
    a = cq.Assembly(name='MAX_M10S_drawing_derived')
    a.add(sub, name='substrate', color=cq.Color(.06, .26, .14))
    plating = None
    for sx in (-1, 1):
        for i, y in enumerate(ys):
            x = sx * W / 2
            barrel = (WP().center(x, y).circle(r).circle(r - .035).extrude(T)
                      .intersect(box(.6, .6, T, (x - sx * .3, y, T / 2))))
            top = box(.55, .7, .03, (x - sx * .275, y, T + .015)).cut(WP().center(x, y).circle(r).extrude(T + .1))
            bot = box(.9, .7, .03, (x - sx * .45, y, .015)).cut(WP().center(x, y).circle(r).extrude(T + .1))
            part = barrel.union(top).union(bot)
            plating = part if plating is None else plating.union(part)
    a.add(plating, name='castellations', color=GOLD)
    # centre ground pad on the underside (visual only)
    a.add(box(3.0, 3.0, .03, (0, 0, .015)), name='bottom_ground_pad', color=GOLD)
    # shield can: inset 0.2 mm, filleted lid with a shallow stamped panel
    cw, cl, ch = W - .4, L - .4, H - T - .03
    can = box(cw, cl, ch, (0, 0, T + .03 + ch / 2)).edges('>Z').fillet(.18)
    can = can.cut(box(cw - 1.6, cl - 1.6, .04, (0, 0, H - .02)))
    a.add(can, name='shield_can', color=TIN)
    # label with markings
    lw, ll, lt = 7.4, 6.2, .02
    z0 = H - .04
    a.add(box(lw, ll, lt, (0, -.2, z0 + lt / 2)), name='label', color=cq.Color(.95, .95, .93))
    ink = None
    zt = z0 + lt
    for txt, size, y in (('u-blox', .95, 1.75), ('MAX-M10S', .85, .55), ('M10S-00B', .5, -.45), ('2632 41A7 0915', .38, -1.2)):
        t = WP().workplane(offset=zt).text(txt, size, .01, halign='center').translate((-.6 if size < .6 else 0, y, 0))
        ink = t if ink is None else ink.union(t)
    rnd = random.Random(10)                     # deterministic illustrative 2D code
    cx, cy, n, c = 2.35, -1.75, 12, .1
    for i in range(n):
        for j in range(n):
            if i == 0 or j == 0 or (rnd.random() < .5 and i < n - 1 and j < n - 1) or (i == n - 1 and j % 2 == 0) or (j == n - 1 and i % 2 == 0):
                ink = ink.union(box(c, c, .01, (cx + (i - n / 2) * c, cy + (j - n / 2) * c, zt + .005)))
    # pin-1 marker: triangle in the pin-1 (top-left) corner of the label
    tri = WP().workplane(offset=zt).polyline([(-3.5, 2.7), (-2.8, 2.7), (-3.5, 2.0)]).close().extrude(.01)
    ink = ink.union(tri)
    a.add(ink, name='marking', color=cq.Color(.05, .05, .05))
    a.export(str(D / 'MAX_M10S_drawing_derived.step'))


# ---- Seiko ML414H-IV01E ---------------------------------------------------
def ml414h():
    a = cq.Assembly(name='ML414H_IV01E_drawing_derived')
    zb, h = .26, 1.41                           # cell bottom (on the - tab), cell height
    R = 2.4
    cup = WP().circle(R).extrude(h - .14).translate((0, 0, zb)).edges('<Z').fillet(.3)
    a.add(cup, name='positive_can', color=NICKEL)
    a.add(WP().circle(R - .12).circle(R - .32).extrude(.06).translate((0, 0, zb + h - .14)), name='gasket', color=cq.Color(.1, .1, .1))
    cap = WP().circle(R - .32).extrude(.14).translate((0, 0, zb + h - .14)).edges('>Z').fillet(.1)
    a.add(cap, name='negative_cap', color=NICKEL)
    # + tab: 2.6 wide, 0.1 thick, across the top at 45 deg, down-leg and corner foot
    ztop = zb + h
    s_bend = 2.5
    u = (1 / math.sqrt(2), 1 / math.sqrt(2))     # along the tab (towards +x,+y = footprint upper right)
    v = (-u[1], u[0])
    def pt(s, t):
        return (s * u[0] + t * v[0], s * u[1] + t * v[1])
    strip = WP().polyline([pt(-1.9, -1.3), pt(s_bend, -1.3), pt(s_bend, 1.3), pt(-1.9, 1.3)]).close().extrude(.1).translate((0, 0, ztop))
    strip = strip.intersect(box(4.8, 4.8, 1, (0, 0, ztop))).edges('|Z').fillet(.3)
    corner = box(10, 10, 5, (2.4 - 5, 2.4 - 5, 2.5))        # keep x,y <= 2.4
    leg = (WP().polyline([pt(s_bend, -1.3), pt(s_bend + .1, -1.3), pt(s_bend + .1, 1.3), pt(s_bend, 1.3)]).close()
           .extrude(ztop + .1)).intersect(corner)
    foot = (WP().polyline([pt(s_bend, -1.3), pt(4, -1.3), pt(4, 1.3), pt(s_bend, 1.3)]).close().extrude(.1)).intersect(corner)
    a.add(strip.union(leg).union(foot), name='positive_tab', color=TIN)
    # - tab: 3.5 wide (x -1.1..2.4) under the cell, 0.2 step down to the solder foot
    under = box(3.5, 3.4, .1, (.65, .3, .16 + .05)).edges('|Z').fillet(.4)
    step = box(3.5, .1, .26, (.65, -1.45, .13))
    sfoot = box(3.5, .95, .1, (.65, -1.9, .05))
    a.add(under.union(step).union(sfoot), name='negative_tab', color=TIN)
    # minimal marking on the cap (model +x reads left to right in board view)
    mark = (WP().workplane(offset=ztop).text('ML414H', .3, .01, halign='center', valign='center')
            .rotate((0, 0, 0), (0, 0, 1), 45).translate((*pt(0, -1.6), 0)))
    a.add(mark, name='marking', color=cq.Color(.15, .15, .15))
    a.export(str(D / 'Seiko_ML414H_IV01E_drawing_derived.step'))


# ---- Q&J CR1220-2 coin-cell clip (LCSC C70381) ------------------------------
def cr1220_2():
    """Q&J CR1220-2 from the vendor drawing, in the footprint frame (rotated 180 deg from the
    drawing so the + side is at -x). Body 14.8 dia knurled, 4.0 high; + contact wall in the
    ear (x -7.85..-4.6, 14.2 wide) with a V spring; - contact is a U spring finger (4.3 wide,
    2.7 slot) from the +x tab to x -4.5 under the cell; tabs 1.8 wide, 0.2 thick, ends at
    x -9.79 / +9.67; pegs 1.00 at x -3.90 and 0.75 at x +3.60. Internal detail is approximate.
    """
    a = cq.Assembly(name='QJ_CR1220_2_drawing_derived')
    BLK = cq.Color(.07, .07, .07)
    R, zf0, zf1, zw = 7.4, .25, 1.0, 3.2            # body radius, floor bottom/top, wall top
    floor = WP().circle(R).extrude(zf1 - zf0).translate((0, 0, zf0))
    floor = floor.cut(box(11.7, 4.6, 2, (1.15, 0, 0)).cut(box(4.4, 2.5, 2, (4.8, 0, 0))))  # U-shaped opening over the - finger
    wall = WP().circle(R).circle(6.45).extrude(zw - zf1).translate((0, 0, zf1))
    wall = wall.cut(box(3, 2.7, 5, (7.4, 0, 2)))                   # finger entry gap at +x
    body = floor.union(wall).cut(box(4, 20, 10, (-4.6 - 2, 0, 5)))  # ear replaces the -x arc
    # ear: back wall and two cheeks around the + contact
    ear = (box(.5, 14.2, 4.0 - zf0, (-7.6, 0, (4.0 + zf0) / 2))
           .union(box(3.25, .8, 4.0 - zf0, (-6.225, 6.7, (4.0 + zf0) / 2)))
           .union(box(3.25, .8, 4.0 - zf0, (-6.225, -6.7, (4.0 + zf0) / 2)))
           .union(box(3.25, 14.2, zf1 - zf0, (-6.225, 0, (zf1 + zf0) / 2))))
    ear = ear.cut(box(1.2, 2.2, .6, (-7.6, 0, zf0 + .3)))          # tab exit
    body = body.union(ear.edges('|Z').fillet(.3))
    # retaining hooks at +/-50 deg on the - side: wall raised to 4.0 with an inward lip
    for ang in (50, -50):
        seg = (WP().circle(R).circle(6.45).extrude(4.0 - zw).translate((0, 0, zw))
               .union(WP().circle(6.5).circle(5.9).extrude(.35).translate((0, 0, 3.45))))
        wedge = (WP().polyline([(0, 0), (9 * math.cos(math.radians(ang - 12)), 9 * math.sin(math.radians(ang - 12))),
                                (9 * math.cos(math.radians(ang + 12)), 9 * math.sin(math.radians(ang + 12)))]).close().extrude(5))
        body = body.union(seg.intersect(wedge))
        for d in (-13.5, 13.5):                                    # flex slots either side
            t = math.radians(ang + d)
            body = body.cut(box(1.2, .45, 3, (6.9 * math.cos(t), 6.9 * math.sin(t), 2.7))
                            .rotate((6.9 * math.cos(t), 6.9 * math.sin(t), 0), (6.9 * math.cos(t), 6.9 * math.sin(t), 1), ang + d))
    # knurled rim
    for i in range(40):
        t = math.radians(i * 9 + 4.5)
        if math.cos(t) * R < -4.7:
            continue
        body = body.cut(WP().center(R * math.cos(t), R * math.sin(t)).circle(.22).extrude(zw - zf0).translate((0, 0, zf0)))
    pegs = (WP().center(-3.9, 0).circle(.5).extrude(.8).translate((0, 0, zf0 - .8))
            .union(WP().center(3.6, 0).circle(.375).extrude(.8).translate((0, 0, zf0 - .8))))
    a.add(body.union(pegs), name='body', color=BLK)
    t = .2
    # + contact: plate in the ear, V spring towards the cell edge (r 6.25), tab out at -x
    plate = box(t, 12.6, 2.9, (-7.23, 0, 1.0 + 1.45))
    v = None
    for sy in (1, -1):
        L = math.hypot(.95, 2.6)
        ang = math.degrees(math.atan2(-sy * 2.6, .95))
        arm = box(L, t, 1.6, (0, 0, 0)).rotate((0, 0, 0), (0, 0, 1), ang).translate((-7.13 + .475, sy * 1.3, 2.2))
        v = arm if v is None else v.union(arm)
    leg = box(t, 1.8, 1.0, (-7.23, 0, .5))
    tabp = box(9.79 - 7.13, 1.8, t, (-(9.79 + 7.13) / 2, 0, t / 2))
    a.add(plate.union(v).union(leg).union(tabp), name='positive_contact', color=TIN)
    # - contact: tab at +x, U finger (legs 0.8 wide) to x -4.5, centre tongue rising to the cell
    zc = .3
    tabm = box(9.67 - 7.0, 1.8, t, ((9.67 + 7.0) / 2, 0, t / 2))
    rise = box(.25, 4.3, zc, (7.1, 0, zc / 2))
    legs = box(11.5, .8, t, (1.25, 1.75, zc + t / 2)).union(box(11.5, .8, t, (1.25, -1.75, zc + t / 2)))
    end = WP().center(-4.0, 0).rect(1.0, 4.3).extrude(t).translate((0, 0, zc)).edges('|Z and <X').fillet(.6)
    flat = box(2.6, 1.6, t, (-2.9, 0, zc + t / 2))
    Lr = math.hypot(3.6, .75)
    ramp = box(Lr, 1.6, t, (0, 0, 0)).rotate((0, 0, 0), (0, 1, 0), -math.degrees(math.atan2(.75, 3.6))).translate((0.2, 0, zc + .45))
    dome = WP().center(2.05, 0).ellipse(.5, .7).extrude(t).translate((0, 0, zc + .85))
    a.add(tabm.union(rise).union(legs).union(end).union(flat).union(ramp).union(dome), name='negative_contact', color=TIN)
    a.export(str(D / 'QJ_CR1220-2_drawing_derived.step'))


if __name__ == '__main__':
    import sys
    if 'cr1220' in sys.argv[1:]:
        cr1220_2()
        print('wrote', D / 'QJ_CR1220-2_drawing_derived.step')
    else:
        max_m10s()
        ml414h()
        cr1220_2()
        print('wrote', D / 'MAX_M10S_drawing_derived.step', D / 'Seiko_ML414H_IV01E_drawing_derived.step',
              D / 'QJ_CR1220-2_drawing_derived.step')
