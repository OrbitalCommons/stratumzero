#!/usr/bin/env python3
"""Adapter rail: mounts a 25 x 27 mm 0.96-inch OLED module (21.0 x 23.0 mm hole grid)
on the StratumZero carrier's 23.30 x 23.80 mm display holes.

ONE part, printed TWICE, with NO supports and NO bridges. A rail runs down each side of
the display (clear of the header and of the parts under the display), in the 4.75 mm gap
between the carrier and the display. Each rail has two pegs down through the carrier's
holes and two up through the display's. The second rail is the same part rotated 180
degrees (flat, about the vertical axis). Melt each peg end over with a soldering iron.

Printing: the rail lies on one long side face, so it is a plain straight strip on the
bed with all four pegs lying flat on the bed, layers running along them. Each peg's
cross-section starts as a flat on the bed and never overhangs more than 45 degrees.
`oled-adapter-rail-print.stl` is already in that orientation.

Why the pegs are not round: (1) the display's hole pattern is not centred on the
carrier's (it sits 0.64 mm toward the header), so an exact-fit rail could not be reused
rotated; each peg must enter a hole that is a little toward the header in one position
and a little away from it in the other, so it is the shape that fits both. The header
pins locate the display; the pegs only clamp. (2) The carrier and display pegs are
1.15 mm apart across the rail but share one print bed, so one of the two is cut short
by the bed plane.

Design coordinates: origin at the centre of the 4-pin header, x to the right, y down the
display (away from the header), z up from the carrier's top surface. Millimetres.

Run: uv run --python 3.12 --with cadquery --with matplotlib python oled_adapter.py
"""
import math
import pathlib
import cadquery as cq

# ---- carrier (boards/stratumzero: DS1 holes relative to J8) ----
CARRIER_X, CARRIER_Y = 11.65, (0.68, 24.48)
CARRIER_HOLE_D, CARRIER_PCB_T = 2.7, 1.6
# ---- the display as received (measured from a caliper photo, +-0.3 mm) ----
DISP_X, DISP_Y = 10.5, (0.44, 23.44)
DISP_HOLE_D, DISP_PCB_T = 2.9, 1.2
# ---- the rail ----
GAP = 4.75                   # carrier top to display underside: 3.0 (header plastic 2.54 + 0.46) plus 1.75 asked for on 2026-12-18
CLEAR = 0.15                 # carrier peg to hole wall (print tolerance)
DISP_CLEAR = 0.35            # display pegs: looser, because the display was measured from a photo
PEG_MAX_W = 2.2              # widest a peg gets
HEAD_OVER = 1.0              # the melted head should be this much wider than its hole
HEAD_T = 0.6                 # assumed thickness of the melted head
STAKE_MAX = 5.0
RAIL_W = 3.0                 # rail width across (x)
RAIL_HALF = 13.2             # rail half-length (y)
BED_SIDE = +1                # +1: the rail's inner face is on the bed; -1: the outer face
SHIFT_CARRIER = 0.50         # of the 0.64 mm between the two pattern centres, taken by the carrier pegs

carrier_c = sum(CARRIER_Y) / 2                   # 12.58
disp_c = sum(DISP_Y) / 2                         # 11.94
CENTRE = carrier_c - SHIFT_CARRIER               # the pair's centre of symmetry (y)
CARRIER_HALF = (CARRIER_Y[1] - CARRIER_Y[0]) / 2
DISP_HALF = (DISP_Y[1] - DISP_Y[0]) / 2
CARRIER_OFF = SHIFT_CARRIER                      # hole centre is this far from the peg centre in y, either way
DISP_OFF = (carrier_c - disp_c) - SHIFT_CARRIER


def lens_hw(x, hole_x, off, r):
    """Half-width in y, at x, of the region inside both circles (centres hole_x, +-off)."""
    dx = x - hole_x
    return math.sqrt(r * r - dx * dx) - off if abs(dx) < r else -1


def bed_plane(side, c_off=CARRIER_OFF, d_off=DISP_OFF):
    """The nearest plane x = const that both pegs can start from with a 0.4 mm flat."""
    for i in range(0, 400):
        x = (9.0 + i * 0.01) if side > 0 else (13.0 - i * 0.01)
        if lens_hw(x, CARRIER_X, c_off, CARRIER_HOLE_D / 2 - CLEAR) >= 0.2 and lens_hw(x, DISP_X, d_off, DISP_HOLE_D / 2 - DISP_CLEAR) >= 0.2:
            return round(x, 2)
    raise SystemExit("no common bed plane")


def peg_profile(hole_x, off, hole_d, clear, bed_x, side, step=0.02):
    """Peg cross-section as (x, half-width in y) from the bed plane upward. Widens at most 45 degrees."""
    r = hole_d / 2 - clear
    pts, x, prev = [], bed_x, None
    while True:
        hw = min(lens_hw(x, hole_x, off, r), PEG_MAX_W / 2)
        if prev is not None:
            hw = min(hw, prev + step)
        if hw < 0.2:
            break
        pts.append((x, hw)); prev = hw
        x = round(x + side * step, 4)
    return pts


def area(profile):
    return sum(abs(profile[i + 1][0] - profile[i][0]) * (profile[i][1] + profile[i + 1][1]) for i in range(len(profile) - 1))


def stake_len(profile, hole_d):
    need = math.pi * HEAD_T * ((hole_d + HEAD_OVER) / 2) ** 2
    return min(STAKE_MAX, math.ceil(need / area(profile) * 10) / 10)


BED_X = bed_plane(BED_SIDE)
CARRIER_PROFILE = peg_profile(CARRIER_X, CARRIER_OFF, CARRIER_HOLE_D, CLEAR, BED_X, BED_SIDE)
DISP_PROFILE = peg_profile(DISP_X, DISP_OFF, DISP_HOLE_D, DISP_CLEAR, BED_X, BED_SIDE)
CARRIER_STAKE = stake_len(CARRIER_PROFILE, CARRIER_HOLE_D)
DISP_STAKE = stake_len(DISP_PROFILE, DISP_HOLE_D)
RAIL_X = sorted((BED_X, BED_X + BED_SIDE * RAIL_W))


def peg_solid(profile, y, length):
    outline = [(x, y + hw) for x, hw in profile] + [(x, y - hw) for x, hw in reversed(profile)]
    return cq.Workplane("XY").polyline(outline).close().extrude(length)


def rail():
    """The right-hand rail. The left is this rotated 180 degrees about (0, CENTRE)."""
    body = cq.Workplane("XY").box(RAIL_W, 2 * RAIL_HALF, GAP, centered=(False, True, False)).translate((RAIL_X[0], CENTRE, 0))
    for s in (-1, 1):
        body = body.union(peg_solid(CARRIER_PROFILE, CENTRE + s * CARRIER_HALF, CARRIER_PCB_T + CARRIER_STAKE).mirror("XY"))
        body = body.union(peg_solid(DISP_PROFILE, CENTRE + s * DISP_HALF, DISP_PCB_T + DISP_STAKE).translate((0, 0, GAP)))
    return body


def clearance(profile, hole_x, hole_d, dy, dx=0.0):
    """Smallest gap between the peg (centred at y = 0) and a hole at (hole_x + dx, dy). Negative: does not fit."""
    return min(hole_d / 2 - math.hypot(x - hole_x - dx, abs(dy) + hw) for x, hw in profile)


if __name__ == "__main__":
    d = pathlib.Path(__file__).parent
    print("options (bed side, carrier share of the 0.64 mm offset -> carrier / display peg sections, mm2):")
    for side in (+1, -1):
        for sc in (0.0, 0.2, 0.34, 0.5, 0.64):
            try:
                b = bed_plane(side, sc, 0.64 - sc)
                a1 = area(peg_profile(CARRIER_X, sc, CARRIER_HOLE_D, CLEAR, b, side)); a2 = area(peg_profile(DISP_X, 0.64 - sc, DISP_HOLE_D, DISP_CLEAR, b, side))
                print(f"  {'inner' if side > 0 else 'outer'} face down, share {sc:.2f}: bed x {b:5.2f}, {a1:.2f} / {a2:.2f}")
            except SystemExit:
                pass

    part = rail()
    cq.exporters.export(part, str(d / "oled-adapter-rail.step"))
    flat = part.translate((-BED_X, -CENTRE, -GAP / 2)).rotate((0, 0, 0), (0, 1, 0), -90 * BED_SIDE)
    bb = flat.val().BoundingBox()
    assert abs(bb.zmin) < 1e-6, bb.zmin
    cq.exporters.export(flat, str(d / "oled-adapter-rail-print.stl"), tolerance=0.01, angularTolerance=0.1)
    print(f"as printed: {bb.xlen:.1f} x {bb.ylen:.1f} mm on the bed, {bb.zlen:.2f} mm tall; {part.val().Volume() / 1000:.2f} cm3 each; print 2; {'inner' if BED_SIDE > 0 else 'outer'} face down (x = {BED_X})")
    for name, prof, hole_x, hole_d, off, stake in (("carrier peg", CARRIER_PROFILE, CARRIER_X, CARRIER_HOLE_D, CARRIER_OFF, CARRIER_STAKE), ("display peg", DISP_PROFILE, DISP_X, DISP_HOLE_D, DISP_OFF, DISP_STAKE)):
        head = 2 * math.sqrt(area(prof) * stake / (math.pi * HEAD_T))
        c = clearance(prof, hole_x, hole_d, off)
        print(f"  {name}: {2 * prof[0][1]:.2f} mm flat on the bed, {2 * max(h for _, h in prof):.2f} mm wide, {abs(prof[-1][0] - prof[0][0]):.2f} mm tall, section {area(prof):.2f} mm2, "
              f"clearance {c:.2f} mm; {stake} mm stake -> head about {head:.1f} mm (hole {hole_d})")
        assert c > 0.12 and head > hole_d + 0.6
        if name == "display peg":
            worst = min(clearance(prof, hole_x, hole_d, off + ey, ex) for ey in (-0.3, 0, 0.3) for ex in (-0.15, 0, 0.15))
            print(f"    worst case if the display holes are 0.3 mm off down the board and 0.15 mm off across: {worst:.2f} mm")
            assert worst > 0
    print(f"  rail spans x {RAIL_X[0]:.2f}..{RAIL_X[1]:.2f}, y {CENTRE - RAIL_HALF:.2f}..{CENTRE + RAIL_HALF:.2f}")

    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.patches import Circle, Polygon, Rectangle
    BG, INK, MUTED, GREEN, BLUE, ORANGE = "#1a1b26", "#c0caf5", "#565f89", "#9ece6a", "#7aa2f7", "#e0af68"
    plt.rcParams.update({"text.color": INK, "axes.labelcolor": INK, "xtick.color": INK, "ytick.color": INK, "axes.edgecolor": MUTED})
    fig, (ax, ax2) = plt.subplots(1, 2, figsize=(12.5, 7.4), gridspec_kw={"width_ratios": [1.15, 1]}, facecolor=BG)
    for a in (ax, ax2):
        a.set_facecolor(BG)
    ax.add_patch(Rectangle((-12.5, -1.38), 25.0, 27.0, fill=False, ec=BLUE, lw=1.2))
    ax.text(-12.4, -1.7, "this display 25 x 27", fontsize=7, color=BLUE)
    ax.add_patch(Rectangle((-5.08, -1.27), 10.16, 2.54, fc=MUTED, ec="none", alpha=0.7))
    for i in range(4):
        ax.add_patch(Circle((-3.81 + 2.54 * i, 0), 0.4, fc=INK))
    ax.text(0, 2.2, "header (J8)", ha="center", fontsize=7)
    for flip in (1, -1):          # right rail, then the same part rotated 180 degrees
        m = lambda x, y: (flip * x, CENTRE + flip * (y - CENTRE))
        ax.add_patch(Polygon([m(RAIL_X[0], CENTRE - RAIL_HALF), m(RAIL_X[1], CENTRE - RAIL_HALF), m(RAIL_X[1], CENTRE + RAIL_HALF), m(RAIL_X[0], CENTRE + RAIL_HALF)], closed=True, fc=ORANGE, ec=ORANGE, alpha=0.45))
        for s in (-1, 1):
            for prof, half, col in ((CARRIER_PROFILE, CARRIER_HALF, GREEN), (DISP_PROFILE, DISP_HALF, BLUE)):
                yc = CENTRE + s * half
                ax.add_patch(Polygon([m(x, yc + hw) for x, hw in prof] + [m(x, yc - hw) for x, hw in reversed(prof)], closed=True, fc=col, ec="none", alpha=0.9))
    for sx in (-1, 1):
        for hy in CARRIER_Y:
            ax.add_patch(Circle((sx * CARRIER_X, hy), CARRIER_HOLE_D / 2, fill=False, ec=GREEN, lw=1.4))
        for hy in DISP_Y:
            ax.add_patch(Circle((sx * DISP_X, hy), DISP_HOLE_D / 2, fill=False, ec=BLUE, lw=1.4))
    for x, y in ((3.81, 4.18), (1.27, 4.18), (-3.81, 4.18), (-6.10, 4.18)):
        ax.add_patch(Rectangle((x - 1.0, y - 0.65), 2.0, 1.3, fc=MUTED, ec=INK, lw=0.4, alpha=0.7))
    ax.text(-1.2, 5.9, "R/C on the carrier", fontsize=7, color=INK, ha="center")
    ax.plot(0, CENTRE, "+", color=ORANGE, ms=10)
    ax.text(0, CENTRE + 1.3, "left rail = right rail rotated 180 deg about this point", fontsize=7, color=ORANGE, ha="center")
    ax.text(0, 29.6, "green: carrier holes (2.7) and down pegs   blue: display holes (2.9) and up pegs", fontsize=7, ha="center")
    ax.set_xlim(-16, 16); ax.set_ylim(31, -4); ax.set_aspect("equal"); ax.set_xlabel("mm"); ax.set_ylabel("mm from the header row")
    ax.set_title("In place, top view", fontsize=10, color=INK)
    # as printed, seen along the rail's length: bed at the bottom, design z across
    ax2.axhline(0, color=INK, lw=2); ax2.text(-10, -0.15, "print bed", fontsize=8, va="top")
    ax2.add_patch(Rectangle((-GAP / 2, 0), GAP, RAIL_W, fc=ORANGE, ec=ORANGE, alpha=0.45))
    ax2.text(0, RAIL_W + 0.12, "rail, end-on", fontsize=7, ha="center")
    for sgn, prof, col, name, length in ((-1, CARRIER_PROFILE, GREEN, "carrier peg", CARRIER_PCB_T + CARRIER_STAKE), (1, DISP_PROFILE, BLUE, "display peg", DISP_PCB_T + DISP_STAKE)):
        h0, h1 = sorted((abs(prof[0][0] - BED_X), abs(prof[-1][0] - BED_X)))
        ax2.add_patch(Rectangle((GAP / 2 if sgn > 0 else -GAP / 2 - length, h0), length, h1 - h0, fc=col, ec="none", alpha=0.35))
        cx = sgn * (GAP / 2 + length + 1.6)
        ax2.add_patch(Polygon([(cx + hw, abs(x - BED_X)) for x, hw in prof] + [(cx - hw, abs(x - BED_X)) for x, hw in reversed(prof)], closed=True, fc=col, ec="none", alpha=0.9))
        ax2.text(cx, h1 + 0.15, f"{name}\nsection {area(prof):.1f} mm2", fontsize=7, ha="center", color=col)
    ax2.set_xlim(-11.5, 11.5); ax2.set_ylim(-0.8, 4.4); ax2.set_aspect("equal"); ax2.set_xlabel("mm"); ax2.set_ylabel("height above the bed, mm")
    ax2.set_title("As printed, end-on: pegs lie on the bed; solid shapes are their cross-sections", fontsize=9, color=INK)
    fig.tight_layout(); fig.savefig(d / "oled-adapter-plan.png", dpi=140, facecolor=BG)
