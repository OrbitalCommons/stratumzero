#!/usr/bin/env python3
"""Laser artwork for a StratumZero case, two files per unit.

Front: a field of stars over the whole face, holes included, running 3 mm past every edge.
Nothing on the front has to line up with anything, so the case only needs to be roughly
centred under the lens. Mark the bare shell before the display, LED block and board go in.
The page is the front face of the case (187.11 x 111.20 mm, origin at its top-left corner
as you look at the front); the stars spill past it.

Back: the OrbitalCommons logo, an icon beside each connector, a plate with the serial
number, MAC address, production date, calibration due date and default network name, and
a QR code that opens the manual. The page is the back plate's outside face (181.71 x 100.20 mm, origin
top-left as you look at the back, so the connectors are on its left edge).

  uv run --python 3.12 --with moms-apriltag --with matplotlib --with numpy --with shapely --with segno \
      python tools/laser/front_panel.py SZ-A-0003 [--pattern stars|contours|truchet|none] [--tags] [--no-qr]
          [--mac e8:3d:c1:42:35:84] [--date 2026-12] [--cal-due 2028-12-29] [--manual-url URL]
          [--mark light|dark] [--color-groups] [--out DIR]

Both are SVGs at 1:1 in millimetres, each with a preview SVG of how the marked face
should look. The whole front is one job, so it needs the 250 mm lens.

SVG top-level groups (each is an independently selectable group in LightBurn / Inkscape,
with logical nested sub-groups so ungrouping never explodes words or icons into loose paths):
  reference   red hairlines, NOT to be marked (ref-outline + ref-screw-holes / ref-led-holes / ref-oled-opening)
  pattern     filled blue shapes: the front's pattern (front panel only)
  apriltags   filled black shapes: tag-0..tag-3 (front panel with --tags only)
  connectors  back plate port icons (connector-usb, connector-in, connector-out, connector-gps)
  logo        back plate OrbitalCommons logo (logo-mark, logo-wordmark)
  data-plate  back plate framed spec table (data-plate-frame, row-serial..row-wifi, each with label-* and value-*)
  qr-block    back plate manual QR code + MANUAL caption (qr-code, qr-caption)

By default all engrave groups use #000000 (LightBurn C00) so they share one set of laser
settings and can be toggled with "Cut Selected Graphics". Pass --color-groups to give each
back-plate group its own standard LightBurn layer colour (data-plate #000000 C00, logo
#00e000 C03, qr-block #ff8000 C05, connectors #00e0e0 C06) for direct Output switches in
LightBurn's Cuts/Layers panel.

--mark light (default) is for a surface the laser lightens: the QR code's white cells and
white border are engraved, and the bare surface is the black. --mark dark is for a
material the laser darkens: its black cells are engraved.

Patterns (--pattern), seeded from the serial number so each unit is different but repeatable:
  stars     dots with a few four-point stars, over everything (default)
  contours  wandering contour lines, kept clear of the holes and 2.5 mm inside the edge
  truchet   a grid of quarter-circle arcs, likewise
  none      no pattern

--tags adds four AprilTags (tag36h11, 8 mm, ids 4n..4n+3 for unit n) above and below the
corners of the LED field. They need a pattern that leaves them clear, so not stars.

Coordinates inside this file are the board's (KiCad x, y in mm), as in the case models:
the case's front face spans x 17.20..204.31 and y 7.20..118.40.
"""
import argparse
import csv
import datetime
import math
import pathlib
import re
import numpy as np
from matplotlib.font_manager import FontProperties
from matplotlib.textpath import TextPath
from shapely import affinity
from shapely.geometry import LineString, MultiLineString, Point, Polygon, box
from shapely.ops import unary_union

# ---- the front face (from boards/stratumzero/case) ----
X0, X1, Y0, Y1, CORNER_R = 17.20, 204.31, 7.20, 118.40, 3.0
LEDS = [(32.0 + 6.0 * i, 48.0 + 12.0 * j) for j in range(4) for i in range(16)]
LED_HOLE_D = 4.0
OLED = (135.5, 79.25, 158.5, 91.25)               # opening: x0, y0, x1, y1 (moved 0.85 mm down, 2026-12-23)
CONNECTORS = (("usb", 30.0), ("in", 50.0), ("out", 70.0), ("gps", 90.0))   # icon, and the centre y of each connector (right edge, seen from the front)
# ---- front layout ----
TAG_MM = 8.0                                      # across the black border (8 cells of 1 mm)
# above and below the four corners of the LED field (holes span x 30..124, y 46..86): TL, TR, BL, BR
TAG_CENTRES = ((36.0, 39.5), (118.0, 39.5), (36.0, 92.5), (118.0, 92.5))
STAR_OVERSCAN = 3.0                               # the star field runs this far past every edge of the face
# ---- the back plate's outside face ----
PX0, PX1, PY0, PY1, PLATE_R = 19.90, 201.61, 9.90, 110.10, 1.0
PLATE_SCREWS, CSK_D = ((24.0, 14.0), (196.0, 14.0), (24.0, 106.0), (196.0, 106.0)), 6.9
ICON_MM = 9.0                                     # icons are drawn in a 24-unit box, ICON_MM across
# what the templates show in place of a unit's own values (same lengths as the real ones)
TEMPLATE_SERIAL = "SZ-A-XXXX"
TEMPLATE_FIELDS = (("serial", TEMPLATE_SERIAL), ("mac", "XX:XX:XX:XX:XX:XX"), ("made", "YYYY-MM"), ("caldue", "YYYY-MM-DD"),
                   ("wifi", "StratumZero-XXXXXX"))
CAL_YEARS = 2                                     # calibration falls due this long after the day the artwork is made
MANUAL_URL = "https://orbitalcommons.github.io/projects/stratumzero/manual/"
# the logo mark (orbitalcommons.github.io/assets/mark.svg, viewBox 0 0 32 64)
MARK_PATHS = ("M16 3C16 10.15 19.85 14 27 14C19.85 14 16 17.85 16 25C16 17.85 12.15 14 5 14C12.15 14 16 10.15 16 3Z",
              "M16 27.5C16 33.025 18.975 36 24.5 36C18.975 36 16 38.975 16 44.5C16 38.975 13.025 36 7.5 36C13.025 36 16 33.025 16 27.5Z",
              "M16 47C16 51.55 18.45 54 23 54C18.45 54 16 56.45 16 61C16 56.45 13.55 54 9 54C13.55 54 16 51.55 16 47Z")
MARK_BOX = (5.0, 3.0, 27.0, 61.0)                 # the ink's bounding box in that viewBox
SANS = FontProperties(family="DejaVu Sans", weight="bold")
MONO = FontProperties(family="DejaVu Sans Mono", weight="bold")


def text_path(s, cap_h, font):
    """Outline of `s` as SVG path data and its width, baseline at y = 0, cap height cap_h (y down)."""
    scale = cap_h / TextPath((0, 0), "H", size=100, prop=font).get_extents().height
    tp = TextPath((0, 0), s, size=100, prop=font)
    x_off = tp.get_extents().x0
    d, verts, codes, i, start = [], tp.vertices, tp.codes, 0, None
    p = lambda k: f"{(verts[k][0] - x_off) * scale:.4f} {-verts[k][1] * scale:.4f}"
    while i < len(codes):
        c = codes[i]
        if c == 1:
            start = p(i)
            d.append("M" + start)
            i += 1
        elif c == 2:
            d.append("L" + p(i))
            i += 1
        elif c == 3:
            d.append("Q" + p(i) + " " + p(i + 1))
            i += 2
        elif c == 4:
            d.append("C" + p(i) + " " + p(i + 1) + " " + p(i + 2))
            i += 3
        elif c == 79:
            if d and start is not None and d[-1] == "L" + start:
                d.pop()
            d.append("Z")
            start = None
            i += 1
        else:
            i += 1
    return "".join(d), tp.get_extents().width * scale


def icon_path(name):
    """A connector icon as SVG path data in a 24 x 24 box (y down), built from simple shapes.

    usb  the USB trident; in / out  an arrow in the direction the signal travels (the connectors
    are on the right edge, so "in" points left, into the case); gps  a satellite over a ground
    point with two signal arcs.
    """
    from shapely import affinity
    from shapely.geometry import LineString, Point, Polygon, box
    from shapely.ops import unary_union
    line = lambda pts, w: LineString(pts).buffer(w / 2, cap_style="flat", join_style="mitre")
    if name == "usb":
        g = unary_union([line([(4, 12), (19.5, 12)], 1.3), Point(3.6, 12).buffer(2.3), Polygon([(19, 9.3), (23.2, 12), (19, 14.7)]),
                         line([(7.5, 12), (11, 7), (15, 7)], 1.2), Point(15.6, 7).buffer(1.7),
                         line([(10.5, 12), (14, 17), (17, 17)], 1.2), box(16.6, 15.3, 20.0, 18.7)])
    elif name in ("in", "out"):
        g = unary_union([line([(8, 12), (21, 12)], 2.4), Polygon([(9.5, 6), (2.5, 12), (9.5, 18)])])
        if name == "out":
            g = affinity.scale(g, xfact=-1, origin=(12, 12))
    elif name == "gps":
        sat = unary_union([box(-2.5, -2.5, 2.5, 2.5), box(-3.6, -0.5, 3.6, 0.5), box(3.6, -2.0, 8.6, 2.0), box(-8.6, -2.0, -3.6, 2.0)])
        sat = sat.difference(unary_union([box(6.0, -2.1, 6.5, 2.1), box(-6.5, -2.1, -6.0, 2.1)]))      # a seam across each panel
        sat = affinity.translate(affinity.rotate(sat, 45, origin=(0, 0)), 14.5, 9.5)
        ground = Point(4, 20)
        wedge = Polygon([(4, 20)] + [(4 + 12 * math.cos(math.radians(a)), 20 + 12 * math.sin(math.radians(a))) for a in range(-84, -5, 3)])
        arcs = unary_union([ground.buffer(r + 0.65).difference(ground.buffer(r - 0.65)).intersection(wedge) for r in (4.3, 7.7)])
        g = unary_union([sat, arcs, ground.buffer(1.4)])
    else:
        raise ValueError(name)
    d = []
    for poly in getattr(g, "geoms", [g]):
        for ring in [poly.exterior, *poly.interiors]:
            d.append("M" + "L".join(f"{x:.3f} {y:.3f}" for x, y in list(ring.coords)[:-1]) + "Z")
    return "".join(d)


def tag_path(tag_id, cx, cy, mark):
    """SVG path data (page coordinates) of the area to engrave for one tag36h11 tag centred at (cx, cy)."""
    from moms_apriltag import TagGenerator2
    cells = TagGenerator2("tag36h11").generate(tag_id, scale=1) > 0        # 8 x 8, True = white, black border included
    grid = np.ones((10, 10), bool); grid[1:9, 1:9] = cells                # one-cell white border
    want = grid if mark == "light" else ~grid
    if mark == "dark":
        want[0, :] = want[-1, :] = False; want[:, 0] = want[:, -1] = False  # the white border is bare material
    m = TAG_MM / 8.0
    x0, y0 = cx - 5 * m, cy - 5 * m
    # one outline for the whole marked area (separate touching cells would leave seams, and
    # overlapping ones cancel in an even-odd fill)
    from shapely.geometry import box
    from shapely.ops import unary_union
    area = unary_union([box(x0 + c * m, y0 + r * m, x0 + (c + 1) * m, y0 + (r + 1) * m) for r in range(10) for c in range(10) if want[r, c]])
    d = []
    for poly in getattr(area, "geoms", [area]):
        for ring in [poly.exterior, *poly.interiors]:
            pts = list(ring.coords)[:-1]
            d.append("M" + "L".join(f"{x - X0:.3f} {y - Y0:.3f}" for x, y in pts) + "Z")
    return "".join(d)


def geom_path(g, dx=0.0, dy=0.0):
    """SVG path data for a shapely (multi)polygon, shifted by (-dx, -dy). Use with fill-rule evenodd."""
    d = []
    for poly in getattr(g, "geoms", [g]):
        if poly.is_empty or poly.geom_type != "Polygon":
            continue
        for ring in [poly.exterior, *poly.interiors]:
            d.append("M" + "L".join(f"{x - dx:.3f} {y - dy:.3f}" for x, y in list(ring.coords)[:-1]) + "Z")
    return "".join(d)


def matrix_geom(cells, x0, y0, m):
    """Union of the True cells of a boolean matrix, as squares of side m with the top-left at (x0, y0)."""
    rows = []
    for r, row in enumerate(cells):                # merge runs along each row first: far fewer boxes to union
        c = 0
        while c < len(row):
            if row[c]:
                e = c
                while e < len(row) and row[e]: e += 1
                rows.append(box(x0 + c * m, y0 + r * m, x0 + e * m, y0 + (r + 1) * m)); c = e
            else:
                c += 1
    return unary_union(rows).simplify(0, preserve_topology=True)


def code_cells(dark, quiet, mark):
    """Cells to engrave for a 2-D code: `dark` is its matrix (True = dark), with `quiet` light cells added all round."""
    n = len(dark) + 2 * quiet
    grid = np.zeros((n, n), bool); grid[quiet:n - quiet, quiet:n - quiet] = np.asarray(dark, bool)
    return ~grid if mark == "light" else grid


def logo_layout(centre, mark_h, text_h, max_w):
    """The logo (three-star mark, then the wordmark) centred at `centre`, shrunk if wider than max_w.

    Returns (mark scale, mark left, mark top, wordmark path, wordmark x, wordmark baseline y).
    """
    mx0, my0, mx1, my1 = MARK_BOX
    gap = 0.19 * mark_h
    _, w0 = text_path("OrbitalCommons", text_h, SANS)
    k = min(1.0, max_w / ((mx1 - mx0) * mark_h / (my1 - my0) + gap + w0))
    mark_h, text_h, gap = mark_h * k, text_h * k, gap * k
    word, word_w = text_path("OrbitalCommons", text_h, SANS)
    s = mark_h / (my1 - my0)
    mark_w = (mx1 - mx0) * s
    left = centre[0] - (mark_w + gap + word_w) / 2
    return s, left, centre[1] - mark_h / 2, word, left + mark_w + gap, centre[1] + text_h / 2


def star(cx, cy, r):
    """A four-point star like the logo's, radius r: four tips joined by curves that sag toward the centre."""
    tips = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]
    pts = []
    for q in range(4):
        (ax, ay), (bx_, by_) = tips[q], tips[(q + 1) % 4]
        for i in range(8):                         # quadratic Bezier from tip to tip, pulled 80% of the way to the centre
            t = i / 8
            qx, qy = cx + 0.2 * ((ax + bx_) / 2 - cx), cy + 0.2 * ((ay + by_) / 2 - cy)
            pts.append(((1 - t) ** 2 * ax + 2 * t * (1 - t) * qx + t * t * bx_, (1 - t) ** 2 * ay + 2 * t * (1 - t) * qy + t * t * by_))
    return Polygon(pts)


def pattern_geom(kind, serial, tags=False):
    """The front's background pattern as one shapely geometry in board coordinates."""
    if kind == "none":
        return None
    rng = np.random.default_rng(int.from_bytes(serial.encode(), "big") % (2 ** 32))
    if kind == "stars":
        # Stars over everything, holes included, and a little past every edge, so the job needs no
        # careful alignment: wherever the case sits, the whole face gets covered.
        o = STAR_OVERSCAN
        cell, shapes = 2.5, []
        for i in range(int((X1 - X0 + 2 * o) / cell) + 1):  # one candidate per grid cell, jittered: even density, no visible grid
            for j in range(int((Y1 - Y0 + 2 * o) / cell) + 1):
                if rng.random() < 0.12:
                    continue
                x, y = X0 - o + (i + rng.uniform(0.1, 0.9)) * cell, Y0 - o + (j + rng.uniform(0.1, 0.9)) * cell
                shapes.append(star(x, y, rng.uniform(1.3, 2.6)) if rng.random() < 0.09 else Point(x, y).buffer(rng.choice([0.2, 0.28, 0.28, 0.4, 0.58]), 8))
        return unary_union(shapes)
    face = box(X0, Y0, X1, Y1).buffer(-2.5 - CORNER_R).buffer(CORNER_R)      # inset, with rounded corners
    half = TAG_MM / 8 * 5
    area = face.difference(unary_union([Point(x, y).buffer(LED_HOLE_D / 2 + 1.6) for x, y in LEDS]
                                       + [box(OLED[0], OLED[1], OLED[2], OLED[3]).buffer(2.0)]
                                       + ([box(cx - half, cy - half, cx + half, cy + half).buffer(1.6) for cx, cy in TAG_CENTRES] if tags else [])))
    if kind == "truchet":
        t, w, lines = 7.0, 0.45, []
        arc = lambda cx, cy, a0: LineString([(cx + t / 2 * math.cos(math.radians(a0 + a)), cy + t / 2 * math.sin(math.radians(a0 + a))) for a in range(0, 91, 6)])
        nx, ny = int((X1 - X0) / t) + 2, int((Y1 - Y0) / t) + 2
        ox, oy = X0 - (nx * t - (X1 - X0)) / 2, Y0 - (ny * t - (Y1 - Y0)) / 2
        for i in range(nx):
            for j in range(ny):
                x, y = ox + i * t, oy + j * t
                if rng.random() < 0.5:
                    lines += [arc(x, y, 0), arc(x + t, y + t, 180)]
                else:
                    lines += [arc(x + t, y, 90), arc(x, y + t, 270)]
        return MultiLineString(lines).buffer(w / 2, cap_style="round").intersection(area)
    if kind == "contours":
        import matplotlib
        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
        gx, gy = np.meshgrid(np.arange(X0 - 2, X1 + 2, 0.4), np.arange(Y0 - 2, Y1 + 2, 0.4))
        f = np.zeros_like(gx)
        for _ in range(9):                         # a few broad hills and hollows
            cx, cy, s, a = rng.uniform(X0, X1), rng.uniform(Y0, Y1), rng.uniform(18, 45), rng.uniform(-1, 1)
            f += a * np.exp(-((gx - cx) ** 2 + (gy - cy) ** 2) / (2 * s * s))
        f += 0.004 * (gx - X0) * rng.uniform(-1, 1) + 0.004 * (gy - Y0) * rng.uniform(-1, 1)
        fig = plt.figure(); cs = plt.contour(gx, gy, f, levels=np.linspace(f.min(), f.max(), 34)); plt.close(fig)
        lines = [LineString(seg) for level in cs.allsegs for seg in level if len(seg) > 3]
        return MultiLineString(lines).buffer(0.2, cap_style="round").intersection(area)
    raise SystemExit(f"unknown pattern {kind!r}")


GROUP_COLORS = {
    "data-plate": "#000000",   # LightBurn C00 Black
    "logo": "#00e000",         # LightBurn C03 Green
    "qr-block": "#ff8000",     # LightBurn C05 Orange
    "connectors": "#00e0e0",   # LightBurn C06 Cyan
    "apriltags": "#000000",    # LightBurn C00 Black
}


def svg_group(gid, items, attrs=""):
    """Wrap non-empty SVG elements in a <g id="..."> group."""
    body = "\n".join(item for item in items if item)
    if not body:
        return ""
    extra = f" {attrs}" if attrs else ""
    return f'<g id="{gid}"{extra}>\n{body}\n</g>'


def build_front(serial, mark="light", pattern="stars", tags=False, color_groups=False):
    ids = []
    if tags:
        m = re.fullmatch(r"SZ-([A-Z])-(\d{4})", serial)
        if not m:
            raise SystemExit(f"serial must look like SZ-A-0003, not {serial!r}")
        ids = [4 * int(m.group(2)) + k for k in range(4)]
        if ids[-1] > 586:
            raise SystemExit("tag36h11 has 587 tags: sequence numbers above 146 need another id scheme")
    X = lambda x: x - X0                       # board coordinates -> page (front face, top-left origin)
    Y = lambda y: y - Y0
    tag_groups, pat = [], []
    for k, (tid, (cx, cy)) in enumerate(zip(ids, TAG_CENTRES) if tags else ()):
        tag_groups.append(svg_group(f"tag-{k}", [f'<path fill-rule="evenodd" d="{tag_path(tid, cx, cy, mark)}"/>']))
    g = pattern_geom(pattern, serial, tags)
    cover = 0.0
    if g is not None and not g.is_empty:
        pat.append(svg_group(f"pattern-{pattern}", [f'<path fill-rule="evenodd" d="{geom_path(g, X0, Y0)}"/>']))
        cover = g.area / ((X1 - X0) * (Y1 - Y0))
    W, H = X1 - X0, Y1 - Y0
    ref = [
        svg_group("ref-outline", [f'<rect x="0" y="0" width="{W:.2f}" height="{H:.2f}" rx="{CORNER_R}"/>']),
        svg_group("ref-led-holes", [f'<circle cx="{X(x):.2f}" cy="{Y(y):.2f}" r="{LED_HOLE_D / 2}"/>' for x, y in LEDS]),
        svg_group("ref-oled-opening", [f'<rect x="{X(OLED[0]):.2f}" y="{Y(OLED[1]):.2f}" width="{OLED[2] - OLED[0]:.2f}" height="{OLED[3] - OLED[1]:.2f}" rx="1.5"/>']),
    ]
    engrave_groups = [("apriltags", tag_groups)] if tag_groups else []
    centres = "; ".join(f"id {t} at ({X(cx):.2f}, {Y(cy):.2f})" for t, (cx, cy) in zip(ids, TAG_CENTRES))
    desc = (f"StratumZero {serial} front panel. Units: mm, origin top-left of the front face. mark={mark}. "
            f"Pattern {pattern}, covering {cover * 100:.0f}% of the face" + (f", running {STAR_OVERSCAN} mm past every edge. " if pattern == "stars" else ". ")
            + (f"AprilTag tag36h11, {TAG_MM} mm across the black border: {centres}." if tags else "No AprilTags."))
    return svg_doc(f"StratumZero {serial} front panel", desc, W, H, ref, engrave_groups, pat, color_groups), desc


def build_back(serial, mac, date, cal_due, manual_url, mark="light", qr_code=True, template=False, color_groups=False):
    """Back plate. The page is its outside face seen from behind, so the board's x axis runs right to left."""
    import segno
    if template:
        values = dict(TEMPLATE_FIELDS)
    else:
        if not re.fullmatch(r"([0-9a-f]{2}:){5}[0-9a-f]{2}", mac):
            raise SystemExit(f"MAC must look like e8:3d:c1:42:35:84, not {mac!r}")
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", cal_due):
            raise SystemExit(f"calibration due date must look like 2028-12-29, not {cal_due!r}")
        values = {"serial": serial, "mac": mac.upper(), "made": date, "caldue": cal_due, "wifi": ap_name(mac)}
    W, H = PX1 - PX0, PY1 - PY0
    X = lambda x: PX1 - x
    Y = lambda y: y - PY0
    k = ICON_MM / 24.0
    # 1) connector icons down the left edge (each icon is its own sub-group so multi-part icons like GPS stay intact).
    #    Seen from behind, "into the case" is to the right, so the arrows swap.
    conn_groups = []
    for name, cy in CONNECTORS:
        shown = {"in": "out", "out": "in"}.get(name, name)
        conn_groups.append(svg_group(
            f"connector-{name}",
            [f'<path fill-rule="evenodd" transform="translate({4.5:.3f} {Y(cy) - ICON_MM / 2:.3f}) scale({k:.5f})" d="{icon_path(shown)}"/>'],
        ))
    # 2) logo across the top: 3-star mark + OrbitalCommons wordmark
    ls, lleft, ltop, word, wx, wy = logo_layout((W / 2 + 4.0, 23.0), 17.0, 5.2, 80.0)
    mx0, my0 = MARK_BOX[:2]
    logo_groups = [
        svg_group("logo-mark", [
            f'<path transform="translate({lleft:.3f} {ltop:.3f}) scale({ls:.5f}) translate({-mx0} {-my0})" d="{d}"/>'
            for d in MARK_PATHS
        ]),
        svg_group("logo-wordmark", [f'<path transform="translate({wx:.3f} {wy:.3f})" d="{word}"/>']),
    ]
    # 3) data plate: rounded outer frame + five row sub-groups (each with label + value sub-groups)
    fields = (("SERIAL", "serial"), ("MAC", "mac"), ("MADE", "made"), ("CAL DUE", "caldue"), ("WI-FI", "wifi"))
    bx0, bx1, row, cap_h, val_h, line = 36.0, 94.0, 9.0, 1.4, 3.0, 0.3
    by0 = 39.0
    frame = box(bx0, by0, bx1, by0 + row * len(fields))
    rules = [frame.buffer(1.2).difference(frame.buffer(1.2 - line))]                     # outer frame with rounded corners
    rules += [box(bx0 - 1.2, by0 + row * i - line / 2, bx1 + 1.2, by0 + row * i + line / 2) for i in range(1, len(fields))]
    plate_groups = [svg_group("data-plate-frame", [f'<path fill-rule="evenodd" d="{geom_path(unary_union(rules))}"/>'])]
    for i, (cap, key) in enumerate(fields):
        y = by0 + row * i
        cd, _ = text_path(cap, cap_h, SANS)
        vd, w = text_path(values[key], val_h, MONO)
        if w > (bx1 - bx0) - 4.0:
            raise SystemExit(f"{cap} value {values[key]!r} is {w:.1f} mm wide: too wide for the {bx1 - bx0:.0f} mm plate")
        # the per-unit fields carry an id, so they can be found (and, in a template, replaced)
        plate_groups.append(svg_group(f"row-{key}", [
            svg_group(f"label-{key}", [f'<path transform="translate({bx0 + 2.0:.3f} {y + 1.7 + cap_h:.3f})" d="{cd}"/>']),
            svg_group(f"value-{key}", [f'<path id="field-{key}" transform="translate({bx0 + 2.0:.3f} {y + row - 1.9:.3f})" d="{vd}"/>']),
        ]))
    engrave_groups = [
        ("connectors", conn_groups),
        ("logo", logo_groups),
        ("data-plate", plate_groups),
    ]
    # 4) QR code to the manual, grouped with its MANUAL caption
    qr_note = "No QR code."
    if qr_code:
        qr = segno.make(manual_url, error="m", micro=False)
        dark = [[bool(v) for v in r] for r in qr.matrix]
        cells = code_cells(dark, 4, mark)
        if mark == "dark":
            cells[:4, :] = cells[-4:, :] = False; cells[:, :4] = cells[:, -4:] = False
        mod = 0.6
        side = len(cells) * mod
        qx, qy = 132.0 - side / 2, 59.0 - side / 2
        md, w = text_path("MANUAL", 2.2, SANS)
        engrave_groups.append(("qr-block", [
            svg_group("qr-code", [f'<path fill-rule="evenodd" d="{geom_path(matrix_geom(cells, qx, qy, mod))}"/>']),
            svg_group("qr-caption", [f'<path transform="translate({132.0 - w / 2:.3f} {qy + side + 2.0 + 2.2:.3f})" d="{md}"/>']),
        ]))
        qr_note = f"QR code (version {qr.version}, {len(dark)} cells of {mod} mm): {manual_url}"
    ref = [
        svg_group("ref-outline", [f'<rect x="0" y="0" width="{W:.2f}" height="{H:.2f}" rx="{PLATE_R}"/>']),
        svg_group("ref-screw-holes", [f'<circle cx="{X(x):.2f}" cy="{Y(y):.2f}" r="{CSK_D / 2}"/>' for x, y in PLATE_SCREWS]),
    ]
    desc = (f"StratumZero {serial} back plate, outside face, seen from behind. Units: mm, origin top-left. mark={mark}. "
            + ("TEMPLATE: the five field-* paths are placeholders, not a real unit. " if template else "")
            + f"Serial {values['serial']}, MAC {values['mac']}, made {values['made']}, calibration due {values['caldue']}, "
            f"default network {values['wifi']}. {qr_note}")
    return svg_doc(f"StratumZero {serial} back plate", desc, W, H, ref, engrave_groups, (), color_groups), desc


def svg_doc(title, desc, W, H, ref, engrave_groups, pat=(), color_groups=False):
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W:.2f}mm" height="{H:.2f}mm" viewBox="0 0 {W:.2f} {H:.2f}">',
        f'<title>{title}</title>',
        f'<desc>{desc}</desc>',
        svg_group("reference", ref, 'fill="none" stroke="#ff0000" stroke-width="0.1"'),
    ]
    if pat:
        parts.append(svg_group("pattern", pat, 'fill="#0000ff" stroke="none"'))
    for gid, items in engrave_groups:
        col = GROUP_COLORS.get(gid, "#000000") if color_groups else "#000000"
        styled = []
        for item in items:
            # Stamp explicit fill/stroke/fill-rule on every engrave <path> so nested <g>
            # groups never lose fill intent in SVG importers (LightBurn / SeaCAD / Inkscape).
            s = re.sub(r'\s+fill-rule="[^"]*"', "", item)
            s = re.sub(r"<path\b", f'<path fill="{col}" stroke="none" fill-rule="evenodd"', s)
            styled.append(s)
        g = svg_group(gid, styled, f'data-layer="engrave" fill="{col}" stroke="none" fill-rule="evenodd"')
        if g:
            parts.append(g)
    parts.append('</svg>\n')
    return "\n".join(p for p in parts if p)


def ap_name(mac):
    """The unit's own access point: StratumZero- plus the last six digits of the soft-AP MAC (station MAC + 1)."""
    return "StratumZero-%06X" % ((int(mac.replace(":", "")[6:], 16) + 1) & 0xFFFFFF)


def ledger_row(serial):
    led = pathlib.Path(__file__).resolve().parents[2] / "devices" / "ledger.csv"
    for row in csv.DictReader(led.open()):
        if row["serial"] == serial:
            return row
    return None


def preview(svg, W, H, r, mark):
    """How the marked face should look: light marks on a dark face (or dark on light with --mark dark)."""
    face, ink, soft = ("#0c0c0e", "#e6e6e6", "#5d5d63") if mark == "light" else ("#d8d8d8", "#202020", "#8a8a8a")
    p = svg.replace(f'width="{W:.2f}mm" height="{H:.2f}mm" viewBox="0 0 {W:.2f} {H:.2f}"', f'width="{(W + 12) * 8:.0f}" height="{(H + 12) * 8:.0f}" viewBox="-6 -6 {W + 12:.2f} {H + 12:.2f}"')
    p = p.replace('<g id="reference" fill="none" stroke="#ff0000" stroke-width="0.1">',
                  f'<rect x="-6" y="-6" width="{W + 12:.2f}" height="{H + 12:.2f}" fill="#1a1b26"/><rect width="{W:.2f}" height="{H:.2f}" rx="{r}" fill="{face}"/>'
                  '<g id="reference" fill="#000000" stroke="none">', 1)
    p = p.replace(f'<rect x="0" y="0" width="{W:.2f}" height="{H:.2f}" rx="{r}"/>', '', 1)
    p = re.sub(r'(data-layer="engrave" fill=")#[0-9a-fA-F]{6}"', rf'\1{ink}"', p)
    p = re.sub(r'(<path\b[^>]*\bfill=")#[0-9a-fA-F]{6}"', rf'\1{ink}"', p)
    return p.replace('<g id="pattern" fill="#0000ff"', f'<g id="pattern" fill="{soft}"', 1)


if __name__ == "__main__":
    here = pathlib.Path(__file__).parent
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("serial", nargs="?", help="e.g. SZ-A-0003 (not with --template)")
    ap.add_argument("--template", action="store_true", help="write the checked-in templates, with placeholders in the per-unit fields")
    ap.add_argument("--mark", choices=("light", "dark"), default="light")
    ap.add_argument("--pattern", choices=("stars", "contours", "truchet", "none"), default="stars")
    ap.add_argument("--mac", help="Wi-Fi station MAC address; default: looked up in devices/ledger.csv")
    ap.add_argument("--date", help="production date, e.g. 2026-12; default: the ledger's 'built' column")
    ap.add_argument("--cal-due", help=f"calibration due date, e.g. 2028-12-29; default: {CAL_YEARS} years from today")
    ap.add_argument("--manual-url", default=MANUAL_URL)
    ap.add_argument("--tags", action="store_true", help="add the four AprilTags to the front (not with the stars pattern)")
    ap.add_argument("--no-qr", action="store_true", help="leave the QR code off the back")
    ap.add_argument("--color-groups", action="store_true",
                    help="give each top-level back-plate group a distinct LightBurn layer colour for Cuts/Layers Output toggles")
    ap.add_argument("--out", help="output directory; default tools/laser/out, or tools/laser/templates with --template")
    a = ap.parse_args()
    if a.template == bool(a.serial):
        ap.error("give a serial number, or --template, not both")
    out = pathlib.Path(a.out or (here / ("templates" if a.template else "out"))); out.mkdir(parents=True, exist_ok=True)
    if a.template:
        serial, mac, date = TEMPLATE_SERIAL, "", ""
        names = {"front-panel": "stratumzero-front-template.svg", "back-plate": "stratumzero-back-template.svg"}
    else:
        serial = a.serial
        if not re.fullmatch(r"SZ-[A-Z]-\d{4}", serial):
            raise SystemExit(f"serial must look like SZ-A-0003, not {serial!r}")
        row = ledger_row(serial) if not (a.mac and a.date) else None
        mac, date = (a.mac or (row or {}).get("mac")), (a.date or (row or {}).get("built"))
        if not mac or not date:
            raise SystemExit(f"{serial} is not in devices/ledger.csv: pass --mac and --date")
        names = {"front-panel": f"{serial}-front-panel.svg", "back-plate": f"{serial}-back-plate.svg"}
    cal_due = a.cal_due
    if not cal_due and not a.template:
        t = datetime.date.today()
        try:
            cal_due = t.replace(year=t.year + CAL_YEARS).isoformat()
        except ValueError:                         # 29 February in a year that has none
            cal_due = t.replace(year=t.year + CAL_YEARS, day=28).isoformat()
    front, fdesc = build_front(serial, a.mark, a.pattern, a.tags and a.pattern != "stars" and not a.template, a.color_groups)
    back, bdesc = build_back(serial, mac.lower(), date, cal_due or "", a.manual_url, a.mark, not a.no_qr, a.template, a.color_groups)
    for name, svg, desc, (W, H, r) in (("front-panel", front, fdesc, (X1 - X0, Y1 - Y0, CORNER_R)), ("back-plate", back, bdesc, (PX1 - PX0, PY1 - PY0, PLATE_R))):
        (out / names[name]).write_text(svg)
        if not a.template:
            (out / names[name].replace(".svg", "-preview.svg")).write_text(preview(svg, W, H, r, a.mark))
        print(out / names[name]); print(" ", desc)
