#!/usr/bin/env python3
"""Adapter bar: mounts a 25 x 27 mm 0.96-inch OLED module (21.0 x 23.0 mm hole grid)
on the StratumZero carrier's 23.30 x 23.80 mm display holes, 4.75 mm above the carrier.

ONE part, printed TWICE. One bar goes across the header end of the display; the second
is the same part rotated 180 degrees (flat, about the vertical axis) and goes across the
other end. Each bar has two pegs down through the carrier's holes and two up through the
display's. Melt each peg end over with a soldering iron (heat staking).

The arch: the middle of the bar is cut away to clear the 4-pin header (a notch through
the full height) and is thinned to a low strip behind it, so nothing but the two ends
touches the underside of the display.

Printing: the bar prints lying on its outer long edge, so all four pegs lie flat on the
bed with the layers running along them. Each peg's cross-section starts as a flat on the
bed and never overhangs more than 45 degrees. The arch prints as one bridge, 11.4 mm
long and 1.6 mm above the bed; its two top corners are chamfered so the bridge itself is
shorter. No supports. `oled-adapter-bar-print.stl` is already in that orientation.
(`oled_adapter_rail.py` is the alternative without a bridge: a rail down each side.)

Why the pegs are not round: the display's hole pattern is not centred on the carrier's
(it sits 0.64 mm toward the header), so an exact-fit bar could not be reused rotated. The
header pins locate the display, so the pegs only need to pass through the holes and be
staked. Each peg must enter a hole that is 0.34 mm (carrier) or 0.30 mm (display) to one
side of it in one position and to the other side in the rotated position, so each peg is
the shape that fits both.

Design coordinates: origin at the centre of the 4-pin header, x to the right, y down the
display (away from the header), z up from the carrier's top surface. Millimetres.

Run: uv run --python 3.12 --with cadquery --with matplotlib python oled_adapter_bar.py
"""
import math
import pathlib
import cadquery as cq

# ---- carrier (boards/stratumzero: DS1 holes relative to J8) ----
CARRIER_X, CARRIER_Y = 11.65, (0.68, 24.48)
CARRIER_HOLE_D, CARRIER_PCB_T = 2.7, 1.6
HEADER_HALF_X, HEADER_Y1 = 5.08, 1.27            # J8 plastic body, 2.54 mm tall
PARTS_Y0 = 3.53                                  # R174/R175/C76/C77 start here (y), under the display
# ---- the display as received (measured from a caliper photo, +-0.3 mm) ----
DISP_X, DISP_Y = 10.5, (0.44, 23.44)
DISP_HOLE_D, DISP_PCB_T = 2.9, 1.2
# ---- the bar ----
GAP = 4.75                   # carrier top to display underside: 3.0 (header plastic 2.54 + 0.46) + 1.75
STAKE = 3.0                  # peg length beyond the far face of each board, to melt over
CLEAR = 0.15                 # carrier peg to hole wall (print tolerance)
DISP_CLEAR = 0.35            # display pegs: looser, because the display was measured from a photo
PEG_MAX_W = 2.2              # widest a peg gets
BAR_HALF_X = 14.0
BAR_DEPTH = 3.2              # bar extent in y
NOTCH_HALF_X, NOTCH_DEPTH = 5.7, 1.6             # clears the header body
NOTCH_CHAMFER = 0.6          # 45 degree corners at the top of the arch, as printed
WEB_T = 1.4                  # the strip behind the notch is low, to stay clear of the display's underside

carrier_c = sum(CARRIER_Y) / 2                   # 12.58
disp_c = sum(DISP_Y) / 2                         # 11.94
SHIFT_CARRIER = 0.34                             # of the 0.64 mm between the two centres
CENTRE = carrier_c - SHIFT_CARRIER               # the pair's centre of symmetry (y)
CARRIER_PEG_Y = CENTRE - (CARRIER_Y[1] - CARRIER_Y[0]) / 2      # header-end bar; the other is mirrored about CENTRE
DISP_PEG_Y = CENTRE - (DISP_Y[1] - DISP_Y[0]) / 2
CARRIER_OFF = abs(CARRIER_PEG_Y - CARRIER_Y[0])  # 0.34: hole centre is this far from the peg centre, either side
DISP_OFF = abs(DISP_PEG_Y - DISP_Y[0])           # 0.30
BED_Y = DISP_PEG_Y - 0.76                        # the bar's outer edge: on the print bed


def peg_profile(peg_y, off, hole_d, clear, step=0.02):
    """Peg cross-section as (y, half-width in x) pairs from the bed plane upward (+y).

    It must enter a hole whose centre is `off` from the peg centre on either side (the
    two positions the bar is used in), staying `clear` from the wall, so it lies inside
    both circles. It is at most PEG_MAX_W wide and widens by at most 45 degrees as it
    leaves the bed, so it prints without support.
    """
    ra = hole_d / 2 - clear
    pts, y, prev = [], BED_Y, None
    while y < peg_y + ra:
        hw = min((math.sqrt(max(ra * ra - (y - c) ** 2, 0)) if abs(y - c) < ra else 0) for c in (peg_y - off, peg_y + off))
        hw = min(hw, PEG_MAX_W / 2)
        if prev is not None:
            hw = min(hw, prev + step)             # 45 degree overhang limit
        if hw < 0.2:
            if pts:
                break
            raise SystemExit("peg does not reach the bed plane: move BED_Y")
        pts.append((y, hw)); prev = hw
        y = round(y + step, 4)
    return pts


def peg_solid(profile, x, length):
    outline = [(x + hw, y) for y, hw in profile] + [(x - hw, y) for y, hw in reversed(profile)]
    return cq.Workplane("XY").polyline(outline).close().extrude(length)


CARRIER_PROFILE = peg_profile(CARRIER_PEG_Y, CARRIER_OFF, CARRIER_HOLE_D, CLEAR)
DISP_PROFILE = peg_profile(DISP_PEG_Y, DISP_OFF, DISP_HOLE_D, DISP_CLEAR)


def notch_outline():
    """The header notch seen from above: open at the bar's outer edge, 45 degree corners at its closed end."""
    n, d, c = NOTCH_HALF_X, NOTCH_DEPTH, NOTCH_CHAMFER
    return [(-n, BED_Y - 1), (n, BED_Y - 1), (n, BED_Y + d - c), (n - c, BED_Y + d), (-n + c, BED_Y + d), (-n, BED_Y + d - c)]


def bar():
    """The header-end bar. The other is this rotated 180 degrees about (0, CENTRE)."""
    body = cq.Workplane("XY").box(2 * BAR_HALF_X, BAR_DEPTH, GAP, centered=(True, False, False)).translate((0, BED_Y, 0))
    # the arch: a notch through the full height for the header, and a low strip behind it
    body = body.cut(cq.Workplane("XY").polyline(notch_outline()).close().extrude(GAP))
    body = body.cut(cq.Workplane("XY").box(2 * NOTCH_HALF_X, BAR_DEPTH, GAP, centered=(True, False, False)).translate((0, BED_Y, WEB_T)))
    for sx in (-1, 1):
        body = body.union(peg_solid(CARRIER_PROFILE, sx * CARRIER_X, CARRIER_PCB_T + STAKE).mirror("XY"))      # down through the carrier
        body = body.union(peg_solid(DISP_PROFILE, sx * DISP_X, DISP_PCB_T + STAKE).translate((0, 0, GAP)))     # up through the display
    return body


def clearance(profile, hole_y, hole_d):
    """Smallest gap between a peg and the wall of a hole centred on the peg in x (negative = does not fit)."""
    return min(hole_d / 2 - math.hypot(hw, y - hole_y) for y, hw in profile)


def area(profile):
    return sum((profile[i + 1][0] - profile[i][0]) * (profile[i][1] + profile[i + 1][1]) for i in range(len(profile) - 1))


if __name__ == "__main__":
    d = pathlib.Path(__file__).parent
    part = bar()
    assert len(part.val().Solids()) == 1 and part.val().isValid()
    cq.exporters.export(part, str(d / "oled-adapter-bar.step"))
    # as it sits on the bed: outer edge (y = BED_Y) down, so design y becomes print z
    flat = part.translate((0, -BED_Y, -GAP / 2)).rotate((0, 0, 0), (1, 0, 0), 90)
    cq.exporters.export(flat, str(d / "oled-adapter-bar-print.stl"), tolerance=0.01, angularTolerance=0.1)
    bb = flat.val().BoundingBox()
    print(f"as printed: {bb.xlen:.1f} x {bb.ylen:.1f} mm on the bed, {bb.zlen:.2f} mm tall (z from {bb.zmin:.2f}); {part.val().Volume() / 1000:.2f} cm3 each; print 2")
    print(f"  arch: bridge {2 * (NOTCH_HALF_X - NOTCH_CHAMFER):.1f} mm long, {NOTCH_DEPTH} mm above the bed; strip behind it {WEB_T} mm x {BAR_DEPTH - NOTCH_DEPTH:.1f} mm; "
          f"{GAP - WEB_T:.2f} mm of room between the strip and the display")
    for name, prof, hole_d in (("carrier peg", CARRIER_PROFILE, CARRIER_HOLE_D), ("display peg", DISP_PROFILE, DISP_HOLE_D)):
        head = 2 * math.sqrt(area(prof) * STAKE / (math.pi * 0.6))
        print(f"  {name}: {2 * prof[0][1]:.2f} mm flat on the bed, {2 * max(h for _, h in prof):.2f} mm wide, {prof[-1][0] - prof[0][0]:.2f} mm tall, section {area(prof):.2f} mm2; "
              f"the {STAKE} mm stake melts to a head about {head:.1f} mm across (hole {hole_d})")
        assert head > hole_d + 0.6, "not enough plastic to stake over this hole"

    worst = 1e9
    for label, flip in (("header end, as printed", False), ("far end, rotated 180", True)):
        for kind, prof, peg_y, holes, hole_d in (("carrier", CARRIER_PROFILE, CARRIER_PEG_Y, CARRIER_Y, CARRIER_HOLE_D), ("display", DISP_PROFILE, DISP_PEG_Y, DISP_Y, DISP_HOLE_D)):
            hole_y = holes[1] if flip else holes[0]
            p = [(2 * CENTRE - y, hw) for y, hw in prof] if flip else prof
            c = clearance(p, hole_y, hole_d); worst = min(worst, c)
            print(f"  {label:24s} {kind} pegs: centre y {(2 * CENTRE - peg_y) if flip else peg_y:5.2f}, holes at {hole_y:5.2f}, clearance {c:.2f} mm")
            if kind == "display":
                for dy in (-0.3, 0.3):
                    cc = clearance(p, hole_y + dy, hole_d)
                    print(f"  {'':24s}   if the display holes are {dy:+.1f} mm from measured: {cc:.2f} mm")
                    assert cc > 0, "display pegs would not enter"
    assert worst > 0.12
    far = [2 * CENTRE - (BED_Y + v) for v in (0, BAR_DEPTH)]
    print(f"  bar spans y {BED_Y:.2f}..{BED_Y + BAR_DEPTH:.2f} (header body ends {HEADER_Y1}, carrier parts start {PARTS_Y0}); far bar {far[1]:.2f}..{far[0]:.2f}")
    assert BED_Y + NOTCH_DEPTH > HEADER_Y1 + 0.2 and BED_Y + BAR_DEPTH < PARTS_Y0 - 0.2 and NOTCH_HALF_X - NOTCH_CHAMFER > HEADER_HALF_X - 0.3
    # the chamfered corners must still clear the header body's corners
    assert (NOTCH_HALF_X - HEADER_HALF_X) + (BED_Y + NOTCH_DEPTH - HEADER_Y1) - NOTCH_CHAMFER > 0.1 * math.sqrt(2)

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
    ax.add_patch(Rectangle((-HEADER_HALF_X, -HEADER_Y1), 2 * HEADER_HALF_X, 2 * HEADER_Y1, fc=MUTED, ec="none", alpha=0.8))
    for i in range(4):
        ax.add_patch(Circle((-3.81 + 2.54 * i, 0), 0.4, fc=INK))
    ax.text(0, -1.7, "header (J8)", ha="center", fontsize=7)
    n, dd, c = NOTCH_HALF_X, NOTCH_DEPTH, NOTCH_CHAMFER
    outline = [(-BAR_HALF_X, BED_Y), (-n, BED_Y), (-n, BED_Y + dd - c), (-n + c, BED_Y + dd), (n - c, BED_Y + dd), (n, BED_Y + dd - c), (n, BED_Y),
               (BAR_HALF_X, BED_Y), (BAR_HALF_X, BED_Y + BAR_DEPTH), (-BAR_HALF_X, BED_Y + BAR_DEPTH)]
    for flip in (False, True):
        m = (lambda y: 2 * CENTRE - y) if flip else (lambda y: y)
        ax.add_patch(Polygon([(x, m(y)) for x, y in outline], closed=True, fc=ORANGE, ec=ORANGE, alpha=0.45))
        for sx in (-1, 1):
            for prof, px, col in ((CARRIER_PROFILE, CARRIER_X, GREEN), (DISP_PROFILE, DISP_X, BLUE)):
                ax.add_patch(Polygon([(sx * px + hw, m(y)) for y, hw in prof] + [(sx * px - hw, m(y)) for y, hw in reversed(prof)], closed=True, fc=col, ec="none", alpha=0.9))
    for sx in (-1, 1):
        for hy in CARRIER_Y:
            ax.add_patch(Circle((sx * CARRIER_X, hy), CARRIER_HOLE_D / 2, fill=False, ec=GREEN, lw=1.4))
        for hy in DISP_Y:
            ax.add_patch(Circle((sx * DISP_X, hy), DISP_HOLE_D / 2, fill=False, ec=BLUE, lw=1.4))
    for x, y in ((3.81, 4.18), (1.27, 4.18), (-3.81, 4.18), (-6.10, 4.18)):
        ax.add_patch(Rectangle((x - 1.0, y - 0.65), 2.0, 1.3, fc=MUTED, ec=INK, lw=0.4, alpha=0.7))
    ax.text(-1.2, 5.9, "R/C on the carrier", fontsize=7, ha="center")
    ax.plot(0, CENTRE, "+", color=ORANGE, ms=10)
    ax.text(0, CENTRE + 1.3, "second bar = first rotated 180 deg about this point", fontsize=7, color=ORANGE, ha="center")
    ax.text(0, 29.6, "green: carrier holes (2.7) and down pegs   blue: display holes (2.9) and up pegs", fontsize=7, ha="center")
    ax.set_xlim(-16, 16); ax.set_ylim(31, -4); ax.set_aspect("equal"); ax.set_xlabel("mm"); ax.set_ylabel("mm from the header row")
    ax.set_title("In place, top view", fontsize=10, color=INK)
    # as printed, seen from the carrier side: bed at the bottom, the arch in the middle
    ax2.axhline(0, color=INK, lw=2); ax2.text(-15, -0.25, "print bed", fontsize=8, va="top")
    ax2.add_patch(Polygon([(x, y - BED_Y) for x, y in outline], closed=True, fc=ORANGE, ec=ORANGE, alpha=0.45))
    ax2.add_patch(Rectangle((-HEADER_HALF_X, 0), 2 * HEADER_HALF_X, HEADER_Y1 - BED_Y, fc=MUTED, ec="none", alpha=0.6))
    ax2.text(0, 0.45, "header sits here", fontsize=7, ha="center")
    ax2.text(0, NOTCH_DEPTH + 0.5, f"arch: {2 * (n - c):.1f} mm bridge, strip {WEB_T} mm thick", fontsize=7, ha="center")
    for sx in (-1, 1):
        for prof, px, col in ((CARRIER_PROFILE, CARRIER_X, GREEN), (DISP_PROFILE, DISP_X, BLUE)):
            ax2.add_patch(Polygon([(sx * px + hw, y - BED_Y) for y, hw in prof] + [(sx * px - hw, y - BED_Y) for y, hw in reversed(prof)], closed=True, fc=col, ec="none", alpha=0.9))
    ax2.set_xlim(-16, 16); ax2.set_ylim(-1.2, 5.0); ax2.set_aspect("equal"); ax2.set_xlabel("mm"); ax2.set_ylabel("height above the bed, mm")
    ax2.set_title("As printed, looking along the pegs (peg cross-sections in colour)", fontsize=9, color=INK)
    fig.tight_layout(); fig.savefig(d / "oled-adapter-plan.png", dpi=140, facecolor=BG)
