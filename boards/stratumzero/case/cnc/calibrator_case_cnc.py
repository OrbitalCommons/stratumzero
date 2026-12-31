#!/usr/bin/env python3
"""CNC-machined variant of the StratumZero case (aluminium, black anodised).

The printed case in ../calibrator_case.dsl is unchanged. This is the same envelope and
the same assembly, reworked so every feature can be cut with ordinary end mills and
drills:

- No honeycomb. Vents are rows of small drilled holes through the top and base walls.
- Every internal corner has a cutter radius (3 mm in the cavity). The board's square
  corners get dog-bone reliefs.
- The four screw bosses are merged into the cavity corners (no thin slots behind them)
  and are tapped M3 directly. The tripod hole is tapped 1/4-20 UNC directly.
- The LED light tubes are one straight 4.0 mm hole each, and the shroud bars come down
  to 1.2 mm above the board: the tallest part there (1.0 mm) plus twice the 0.1 mm clearance.
  The printed case stops at 1.6 mm.
- Where the printed case has clear inserts (64 LED windows and the PPS window) there
  are just holes, to be back-filled with clear epoxy.
- Nothing is engraved: tags and labels are laser-marked after anodising.

Frame (same as the printed case): X = KiCad x, Y = -KiCad y, Z = 0 at the board's top
surface, board in Z -1.6..0. The window face (+Z) is the front.

Run: uv run --python 3.12 --with cadquery python calibrator_case_cnc.py [--check-board]
"""
import math
import pathlib
import sys
import cadquery as cq

# ---- envelope (identical to the printed case) ----
CLR = 0.4            # board edge to wall
WALL = 2.4
TOP = 2.0            # front skin
H_IN = 7.6           # board top to the underside of the skin
GAP_BELOW = 2.4      # board bottom to the back plate
PLATE_T = 3.0
BASE = 8.0           # bottom wall, carries the tripod thread
CORNER_R = 3.0       # outside vertical edges
TB = 1.6             # board thickness
# ---- machining ----
CAV_R = 3.0          # internal corner radius in the cavity (6 mm cutter, 14.6 mm deep)
DOGBONE_R = 1.6      # relief for the board's square corners
BOSS = 7.9           # corner block, measured from the cavity walls (hole is 4.4 in)
TAP_DRILL_M3 = 2.5
TAP_DEPTH = 7.0      # drilled depth; M3x0.5 thread 6 mm deep
# ---- LEDs ----
LED_HOLE = 4.0       # one straight hole per LED, through the bar and the skin
TUBE_WALL = 1.0      # bar is LED_HOLE + 2 x TUBE_WALL wide
TALLEST_NEAR_LED = 1.0   # tallest part under or in the shroud: LED 0.9 + 0.1 (the 47 pF 0805 beside it, CL21C470JBANNNC, is 0.65 + 0.10;
                         # the board STEP draws it 1.25 tall, which is the generic model, not the part)
PART_CLEAR = 0.1         # one clearance unit: the parts' height tolerance, also JLC's general machining tolerance
TUBE_GAP = TALLEST_NEAR_LED + 2 * PART_CLEAR      # bar underside above the board: 1.2 (printed case: 1.6)
# ---- vents ----
VENT_D_FRONT = 2.5   # row in front of the board (component side)
VENT_D_BACK = 2.0    # row behind the board (2.4 mm gap)
VENT_PITCH = 6.0
TOP_VENTS = True     # the top row needs its own setup; set False to save one
# ---- tripod ----
TRIPOD_DRILL = 5.1   # tap drill for 1/4-20 UNC
TRIPOD_DEPTH = 6.5
# ---- back plate ----
PLATE_CLR = 0.3
CSK_D = 6.9          # ISO 10642 M3 head
H1_POCKET = 1.6

ZT = H_IN + TOP
ZB = -TB - GAP_BELOW - PLATE_T
IX0, IX1 = 20.0 - CLR, 201.66 + 0.25          # right side reaches the SMA flange backs
IY0, IY1 = -110.0 - CLR, -10.0 + CLR
OX0, OX1, OY0, OY1 = IX0 - WALL, IX1 + WALL, IY0 - BASE, IY1 + WALL
HOLES = [(24.0, -14.0), (196.0, -14.0), (24.0, -106.0), (196.0, -106.0)]
LEDS = [(32.0 + 6.0 * i, -(48.0 + 12.0 * j)) for j in range(4) for i in range(16)]
SMA_Y, SMA_Z, SMA_R = (-50.0, -70.0, -90.0), 0.5, 3.6
PPS_Y, PPS_Z, PPS_R = -79.975, 0.8, 1.75
TX, TZ = (OX0 + OX1) / 2, (ZB + ZT) / 2


def rbox(x0, y0, z0, x1, y1, z1, r, axis="Z"):
    b = cq.Workplane("XY").box(x1 - x0, y1 - y0, z1 - z0).translate(((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2))
    return b.edges("|" + axis).fillet(r) if r > 0 else b


def milled(points, r, z0, z1):
    """A pocket with outline `points`, as an end mill of radius r actually leaves it."""
    return cq.Workplane("XY").polyline(points).close().offset2D(-r).offset2D(r).extrude(z1 - z0).translate((0, 0, z0))


def cyl(axis, a, b, r, c0, c1):
    """Cylinder along `axis` between c0 and c1; (a, b) are the other two coordinates in x, y, z order."""
    pnt, d = {"X": ((c0, a, b), (1, 0, 0)), "Y": ((a, c0, b), (0, 1, 0)), "Z": ((a, b, c0), (0, 0, 1))}[axis]
    return cq.Workplane("XY").add(cq.Solid.makeCylinder(r, c1 - c0, cq.Vector(*pnt), cq.Vector(*d)))


def vent_xs():
    xs, x = [], TX - VENT_PITCH * 13
    while x <= TX + VENT_PITCH * 13 + 1e-6:
        if IX0 + BOSS + 2 < x < IX1 - BOSS - 2:
            xs.append(round(x, 3))
        x += VENT_PITCH
    return xs


def shell():
    body = rbox(OX0, OY0, ZB, OX1, OY1, ZT, CORNER_R)
    rect = [(IX0, IY0), (IX1, IY0), (IX1, IY1), (IX0, IY1)]
    # back of the cavity up to just below the SMA centre line: with a relief behind the lower
    # half of each SMA flange, which swings into the wall while the board is tilted in
    relief = [(IX0, IY0), (IX1, IY0)]
    for sy in sorted(SMA_Y):
        relief += [(IX1, sy - 6.4), (IX1 + 0.6, sy - 6.4), (IX1 + 0.6, sy + 6.4), (IX1, sy + 6.4)]
    relief += [(IX1, IY1), (IX0, IY1)]
    body = body.cut(milled(relief, CAV_R, ZB - 1, -0.5)).cut(milled(rect, CAV_R, -0.6, 0.0))
    for cx, cy in ((IX0, IY0), (IX1 - 1.91, IY0), (IX1 - 1.91, IY1), (IX0, IY1)):     # the board's four corners
        sx, sy = (1 if cx < 100 else -1), (1 if cy < -60 else -1)
        body = body.cut(cyl("Z", cx + sx * (CLR + 0.5), cy + sy * (CLR + 0.5), DOGBONE_R, ZB - 1, 0.0))
    # in front of the board: the same pocket less a block in each corner for the screws
    b = BOSS
    plus = [(IX0 + b, IY0), (IX1 - b - 1.91, IY0), (IX1 - b - 1.91, IY0 + b), (IX1, IY0 + b), (IX1, IY1 - b), (IX1 - b - 1.91, IY1 - b),
            (IX1 - b - 1.91, IY1), (IX0 + b, IY1), (IX0 + b, IY1 - b), (IX0, IY1 - b), (IX0, IY0 + b), (IX0 + b, IY0 + b)]
    body = body.cut(milled(plus, CAV_R, -0.01, H_IN))
    for hx, hy in HOLES:
        body = body.cut(cyl("Z", hx, hy, TAP_DRILL_M3 / 2, -1.0, TAP_DEPTH))
    # LED shroud: one bar per row, one straight hole per LED
    half = LED_HOLE / 2 + TUBE_WALL
    for j in range(4):
        ly = -(48.0 + 12.0 * j)
        body = body.union(rbox(29.0, ly - half, TUBE_GAP, 125.0, ly + half, H_IN + 0.5, 0))
    for lx, ly in LEDS:
        body = body.cut(cyl("Z", lx, ly, LED_HOLE / 2, 0.0, ZT + 1))
    # OLED aperture and the pocket for the tips of the J8 header pins
    body = body.cut(rbox(135.5, -91.25, H_IN - 1, 158.5, -79.25, ZT + 1, 1.5))   # 0.85 mm lower than first drawn: measured on a built unit
    body = body.cut(rbox(141.0, -76.9, H_IN - 1, 153.0, -73.9, H_IN + 1.4, 1.49))
    # right wall: SMA holes, PPS window hole, USB-C opening with a recess for the plug body
    for sy in SMA_Y:
        body = body.cut(cyl("X", sy, SMA_Z, SMA_R, IX1 - 1, OX1 + 1))
    body = body.cut(cyl("X", PPS_Y, PPS_Z, PPS_R, IX1 - 1, OX1 + 1))
    body = body.cut(rbox(IX1 - 1, -34.8, -0.4, OX1 + 1, -25.2, 3.6, 1.0, "X"))
    body = body.cut(rbox(IX1 + 0.8, -36.6, -1.9, OX1 + 1, -23.4, 5.1, 1.5, "X"))
    # vents: drilled through the base and (optionally) the top wall, in front of and behind the board
    for x in vent_xs():
        for z, d in ((3.8, VENT_D_FRONT), (-2.8, VENT_D_BACK)):
            if abs(x - TX) > 8.0:
                body = body.cut(cyl("Y", x, z, d / 2, OY0 - 1, IY0 + 1))
            if TOP_VENTS:
                body = body.cut(cyl("Y", x, z, d / 2, IY1 - 1, OY1 + 1))
    # tripod: tap drill, blind inside the base, with a lead-in chamfer
    body = body.cut(cyl("Y", TX, TZ, TRIPOD_DRILL / 2, OY0 - 1, OY0 + TRIPOD_DEPTH))
    cone = cq.Solid.makeCone(TRIPOD_DRILL / 2 + 0.6, TRIPOD_DRILL / 2, 0.6, cq.Vector(TX, OY0, TZ), cq.Vector(0, 1, 0))
    return body.cut(cq.Workplane("XY").add(cone))


def plate():
    ztop = -TB - GAP_BELOW
    zb = ztop - PLATE_T
    c = PLATE_CLR
    p = rbox(IX0 + c, IY0 + c, zb, IX1 - c, IY1 - c, ztop, CAV_R - c)
    # a pad under each board corner (the standoff), cut back from the board's outline
    for hx, hy in HOLES:
        sx, sy = (1 if hx < 100 else -1), (1 if hy < -60 else -1)
        x0, y0 = hx - sx * 3.6, hy - sy * 3.6
        pad = rbox(min(x0, hx + sx * 3.5), min(y0, hy + sy * 3.5), ztop - 0.5, max(x0, hx + sx * 3.5), max(y0, hy + sy * 3.5), -TB, 1.0)
        p = p.union(pad).cut(cyl("Z", hx, hy, 1.7, zb - 1, 0.0))
        csk = cq.Solid.makeCone(CSK_D / 2 + 0.05, 1.7, CSK_D / 2 + 0.05 - 1.7, cq.Vector(hx, hy, zb), cq.Vector(0, 0, 1))
        p = p.cut(cq.Workplane("XY").add(csk))
    # blind pocket for the H1 module-clamp nut
    return p.cut(cyl("Z", 155.0, -36.8, 4.1, ztop - H1_POCKET, ztop + 1))


if __name__ == "__main__":
    d = pathlib.Path(__file__).parent
    s, p = shell(), plate()
    for name, part in (("calibrator_case_cnc_shell", s), ("calibrator_case_cnc_backplate", p)):
        cq.exporters.export(part, str(d / f"{name}.step"))
        bb = part.val().BoundingBox()
        solids = part.val().Solids() if hasattr(part.val(), "Solids") else [part.val()]
        vol = part.val().Volume()
        print(f"{name}: {bb.xlen:.2f} x {bb.ylen:.2f} x {bb.zlen:.2f} mm, {vol / 1000:.1f} cm3, {vol * 2.70 / 1000:.0f} g in 6061, {len(solids)} solid(s), valid {part.val().isValid()}")
        assert len(solids) == 1 and part.val().isValid()
    print(f"shell x plate overlap: {s.intersect(p).val().Volume():.4f} mm3")
    xs = vent_xs()
    n_base = sum(1 for x in xs if abs(x - TX) > 8.0)
    print(f"vents: {2 * n_base} holes in the base, {2 * len(xs) if TOP_VENTS else 0} in the top wall; open area {((n_base + (len(xs) if TOP_VENTS else 0)) * math.pi / 4 * (VENT_D_FRONT ** 2 + VENT_D_BACK ** 2)):.0f} mm2")
    print(f"LED bar: {LED_HOLE + 2 * TUBE_WALL:.1f} mm wide, underside {TUBE_GAP} mm above the board; web between holes {6.0 - LED_HOLE:.1f} mm; slot between bars {12.0 - LED_HOLE - 2 * TUBE_WALL:.1f} mm")
    print(f"skin left over the J8 pin pocket {TOP - 1.4:.1f} mm; over the M3 holes {ZT - TAP_DEPTH:.1f} mm; base left behind the tripod hole {BASE - TRIPOD_DEPTH:.1f} mm")
    cq.exporters.export(s.rotate((0, 0, 0), (1, 0, 0), 0), str(d / "shell-front.svg"), opt={"projectionDir": (0.4, -0.5, 0.8), "showHidden": False, "width": 1100, "height": 700})
    cq.exporters.export(s, str(d / "shell-back.svg"), opt={"projectionDir": (-0.4, -0.5, -0.8), "showHidden": False, "width": 1100, "height": 700})
    cq.exporters.export(p, str(d / "backplate-inside.svg"), opt={"projectionDir": (0.4, -0.5, 0.8), "showHidden": False, "width": 1100, "height": 700})

    if "--check-board" in sys.argv:
        board = cq.importers.importStep(str(d / "../../fab/calibrator.step"))
        # the STEP is in KiCad's frame with the board top at z = 1.6 and y already negated
        bb = board.val().BoundingBox()
        print(f"board STEP bounds x {bb.xmin:.2f}..{bb.xmax:.2f}, y {bb.ymin:.2f}..{bb.ymax:.2f}, z {bb.zmin:.2f}..{bb.zmax:.2f}")
        for name, part in (("shell", s), ("plate", p)):
            for dz in (0.0, -TB):
                print(f"  {name} x board (board shifted {dz} in z) overlap: {part.intersect(board.translate((0, 0, dz))).val().Volume():.3f} mm3")
