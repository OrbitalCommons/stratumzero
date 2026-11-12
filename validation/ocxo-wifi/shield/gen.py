#!/usr/bin/env python3
"""Fold-up copper-foil RF shields for the OCXO Wi-Fi problem (issue #6).

  ocxo      22.5 x 17.2 x 5.5 mm box over the carrier's Y1 OCXO ground island
  affogato  18.9 x 12.7 x 2.0 mm can over the module's ESP32-S2 end (U.FL left outside)

For each target, reads the PCB and writes:
  <target>-placement.svg/png  top view: wall lines, solder spots, Kapton patches
  <target>-flat-1to1.pdf/svg  print at 100 %: copper net + Kapton liner, 1:1 scale
  <target>-flat-preview.png
Run: uv run --with matplotlib --with shapely python gen.py [ocxo|affogato ...]
The Affogato module PCB is fetched (pinned commit) from OrbitalCommons/affogato with `gh`.
"""
import math, pathlib, re, subprocess, sys
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.path import Path
from matplotlib.patches import Rectangle, Circle, Polygon
from shapely.geometry import Polygon as SPoly, box as sbox
from shapely.ops import unary_union

D = pathlib.Path(__file__).parent
AFFOGATO_SHA = "2922cc6a67857daa6a7e9e35e474897ab73e7986"


def affogato_pcb():
    p = D / f".module-{AFFOGATO_SHA[:8]}.kicad_pcb"
    if not p.exists():
        p.write_bytes(subprocess.run(
            ["gh", "api", f"repos/OrbitalCommons/affogato/contents/current-df40-connectors/module.kicad_pcb?ref={AFFOGATO_SHA}",
             "-H", "Accept: application/vnd.github.raw"], check=True, capture_output=True).stdout)
    return p


# Walls are the inside-face lines in board coordinates (mm, y down). Notches are
# "mouse holes" cut up from the wall foot: (wall, centre along the wall, width, height).
TARGETS = dict(
    ocxo=dict(
        pcb=lambda: D.parents[2] / "boards/stratumzero/calibrator.kicad_pcb",
        region=(136.5, 49.0, 172.5, 80.5),
        L=143.1, R=165.6, T=55.4, B=72.6, H=5.5, F=1.5, TAB=3.0, need=0.6,
        spots=[(x, 55.4) for x in (144.0, 148.0, 152.0, 156.0, 160.2, 164.5)] +
              [(x, 72.6) for x in (144.0, 148.0, 152.0, 156.0, 160.0, 164.0)] +
              [(143.1, y) for y in (57.5, 60.0, 62.8, 66.5, 70.9)] +
              [(165.6, y) for y in (55.8, 59.2, 61.4, 65.8, 68.0, 70.7)],
        notches=[], probe=(163.0, 56.587),
        red=("OCXO_CLK", "FPGA_IOB_3B_G6"),
        outlines=[((145.0, 49.0, 165.0, 55.0), "Affogato module (FPGA end), 2 mm above carrier", (155, 52.0)),
                  ((153.15, 59.78, 162.85, 67.28), None, None)],
        labels=dict(Y1=(0, 0), U15=(0, 4.6), R173=(-1.9, 0.9), TP16=(0.3, -0.9), TP8=(0, 1.2), TP6=(0, -0.9),
                    C70=(0, 1.1), C71=(0, -0.9), C73=(0, -0.9), C74=(0, -0.9), R178=(-1.7, 0), J8=(0, -1.6), C2=(-1.4, 0)),
        dims=[((143.1, 75.8, 165.6, 75.8), "22.5 mm inside", (0, 0)), ((169.0, 55.4, 169.0, 72.6), "17.2\nmm", (0.9, 0)),
              ((143.1, 63.53, 153.15, 63.53), "10.0 to Y1 body", (0, -0.6)), ((162.85, 67.6, 165.6, 67.6), "2.75", (0, 0.6)),
              ((158, 59.78, 158, 55.4), "4.4", (0.8, 0)), ((156.5, 67.28, 156.5, 72.6), "5.3", (0.8, 0))],
        legend_at=(137.0, 76.2), label_size=8,
        title="Y1 OCXO shield: 22.5 x 17.2 x 5.5 mm box on the OCXO ground island (carrier top view, mm)",
        lid_label="lid (inside face up)", wall_labels=("top wall: against module edge", "bottom wall (J8 side)"),
        notes=[
            "Y1 OCXO shield, issue #6. Inside 22.5 x 17.2 mm, walls 5.5 mm, 1.5 mm outward foot flange, 3 mm corner tabs.",
            "",
            "Red dashed = fold DOWN (walls, corner tabs). Blue dotted = fold the foot flange OUT. Hole = probe access to TP16.",
            "",
            "1. Copper: laminate two layers of copper tape sticky-to-sticky, so both faces are bare, solderable copper",
            "   (stiffer walls, no adhesive on the solder faces). Tape this sheet to the template; cut on the black line.",
            "2. Score the fold lines lightly (dull blade or dry ballpoint). Stick the Kapton liner on the inside face.",
            "3. Fold the walls down over a 22.5 x 17.2 mm block (stacked PCB scrap). Wrap the corner tabs around",
            "   the outside of the L/R walls and solder each corner seam full length. Fold the foot flanges out.",
            "4. Board: scrape solder mask at spots 1-23 (ocxo-placement.png) to bare copper and tin them. Put Kapton",
            "   patches where traces pass under the walls (purple). Probe TP6/TP8/TP16 now: they go under the lid.",
            "5. Place: top wall touching the module's FPGA-end edge; left wall 10.0 mm left of Y1's body; Y1 must not",
            "   touch the lid. Tack two opposite corners, then solder the flange at every spot. Gaps between joints <= 5 mm.",
            "6. Run the toggle image; the OLED 'ok %' during ON phases should stay near 100 %.",
        ]),
    affogato=dict(
        pcb=affogato_pcb,
        region=(98.5, 100.6, 121.5, 125.4),
        L=100.6, R=119.5, T=107.0, B=119.7, H=2.0, F=0.0, TAB=2.0, need=0.25,
        spots=[(x, 107.0) for x in (101.2, 104.0, 107.0, 109.8, 111.2, 113.9, 116.6, 119.0)] +
              [(119.5, y) for y in (108.0, 110.6, 113.2, 115.8, 118.3)] +
              [(x, 119.7) for x in (117.3, 114.4, 109.8, 105.4, 104.05, 102.8, 101.0)] +
              [(100.6, y) for y in (118.4, 115.8, 113.2, 110.6, 108.0)],
        notches=[("top", 112.2, 1.4, 0.5), ("bottom", 118.55, 1.6, 1.6)], probe=None,
        red=("/RF_ANT", "/RF_IN"),
        outlines=[((100.0, 101.45, 120.0, 125.4), None, None),
                  ((106.5, 112.0, 113.5, 119.0), None, None)],
        labels={"J3": (0, -2.9), "U1": (0, 0), "Y1": (0, 2.0), "C60": (1.3, 0.9), "U3": (0, 2.6), "U4": (0, 2.4),
                "L1": (0, -1.0), "C33": (-1.3, 0), "C34": (-1.3, 0), "C2": (1.4, 0), "C1": (1.4, 0), "L3": (-1.2, 0),
                "C62": (0, 1.0), "R20": (0, 1.0), "C41": (0, 1.0)},
        dims=[((100.6, 122.6, 119.5, 122.6), "18.9 mm inside", (0, 0)), ((120.9, 107.0, 120.9, 119.7), "12.7", (0.0, 0)),
              ((100.0, 104.0, 100.6, 104.0), "0.6", (0, -0.6)), ((119.5, 104.0, 120.0, 104.0), "0.5", (0, -0.6)),
              ((103.0, 101.45, 103.0, 107.0), "5.55 from\nmodule top edge", (2.4, 0))],
        legend_at=(98.9, 123.4), label_size=7.5,
        title="Affogato ESP32 shield: 18.9 x 12.7 x 2.0 mm can, U.FL outside (module top view, mm)",
        lid_label="lid (inside face up)", wall_labels=("top wall: U.FL side, RF notch", "bottom wall: notch over C60"),
        notes=[
            "Affogato ESP32-S2 can, issue #6. Inside 18.9 x 12.7 mm, walls 2.0 mm, no flange, 2 mm corner tabs.",
            "Notches: 1.4 x 0.5 mm over the RF trace (top wall), 1.6 x 1.6 mm over C60 (bottom wall, right end).",
            "Red dashed = fold DOWN. The U.FL (J3) stays outside the can; mate the antenna cable before fitting it.",
            "",
            "1. Copper: two layers of copper tape laminated sticky-to-sticky (both faces bare copper). Cut on the black line.",
            "2. Stick the Kapton liner on the inside face. Fold the walls down over a 18.9 x 12.7 mm block; solder the corners.",
            "3. Module (off the carrier, on a clean surface): lay 1.5 mm Kapton strips along all four wall lines, leaving",
            "   gaps at spots 1-25 (affogato-placement.png). The walls run 0.1-0.3 mm from 0402/QFN pads: the strips are",
            "   what stops a short. Scrape the mask at each spot with a fine blade; tin with a fine tip and very little solder.",
            "4. Place: left/right walls 0.6/0.5 mm inside the module edges; top wall just below the U.FL body, notch over",
            "   the RF trace; bottom-right notch over C60. Nothing may touch the lid. Tack two opposite corners, then solder",
            "   the wall foot at every spot. Check for shorts: 5V (C60), 3V3 and GND must not be connected to each other.",
            "5. Refit the module, run the toggle image; the OLED 'ok %' during ON phases should stay near 100 %.",
        ]),
)

BG, FG, MUTED = "#1a1b26", "#c0caf5", "#565f89"
BLUE, GREEN, RED, ORANGE, PURPLE = "#7aa2f7", "#9ece6a", "#f7768e", "#e0af68", "#bb9af7"


def load(pcb, reg):
    s = pcb.read_text()
    def inreg(x, y, m=2): return reg[0]-m < x < reg[2]+m and reg[1]-m < y < reg[3]+m
    pads, fps = [], {}
    for f in re.split(r"\n\t\(footprint ", s)[1:]:
        ref = re.search(r'\(property "Reference" "([^"]+)"', f).group(1)
        at = re.search(r"\n\t\t\(at ([-\d.]+) ([-\d.]+) ?([-\d.]*)\)", f)
        x, y, rot = float(at.group(1)), float(at.group(2)), float(at.group(3) or 0)
        if not inreg(x, y, 6): continue
        fps[ref] = (x, y)
        for p in re.finditer(r'\(pad "(\w*)" (\w+) (\w+)\s*\(at ([-\d.]+) ([-\d.]+) ?([-\d.]*)\)\s*\(size ([-\d.]+) ([-\d.]+)\)(.*?)\n\t\t\)', f, re.S):
            a = math.radians(-rot); px, py = float(p.group(4)), float(p.group(5))
            w, h = float(p.group(7)), float(p.group(8))
            if round(float(p.group(6) or 0) % 180) == 90: w, h = h, w
            lay = re.search(r"\(layers ([^)]*)\)", p.group(9)).group(1)
            if "F.Cu" not in lay and "*.Cu" not in lay: continue
            net = re.search(r'\(net (?:\d+ )?"([^"]*)"', p.group(9))
            pads.append(dict(x=x+px*math.cos(a)-py*math.sin(a), y=y+px*math.sin(a)+py*math.cos(a), w=w, h=h,
                             shape=p.group(3), net=net.group(1) if net else ""))
    tracks = [dict(x1=float(m[0]), y1=float(m[1]), x2=float(m[2]), y2=float(m[3]), w=float(m[4]), net=m[6])
              for m in re.findall(r'\(segment\s*\(start ([-\d.]+) ([-\d.]+)\)\s*\(end ([-\d.]+) ([-\d.]+)\)\s*\(width ([\d.]+)\)\s*\(layer "([^"]+)"\)\s*\(net (?:\d+ )?"?([^")]*)"?\)', s)
              if m[5] == "F.Cu" and (inreg(float(m[0]), float(m[1])) or inreg(float(m[2]), float(m[3])))]
    vias = [dict(x=float(m[0]), y=float(m[1]), d=float(m[2]), net=m[3])
            for m in re.findall(r'\(via\s*\(at ([-\d.]+) ([-\d.]+)\)\s*\(size ([\d.]+)\).*?\(net (?:\d+ )?"?([^")]*)"?\)', s, re.S)
            if inreg(float(m[0]), float(m[1]))]
    fills = []
    for z in re.split(r"\n\t\(zone", s)[1:]:
        nn = re.search(r'\(net (?:\d+ )?"([^"]*)"\)', z) or re.search(r'\(net_name "([^"]*)"\)', z)
        if not nn or nn.group(1) != "GND": continue
        for fp in re.finditer(r'\(filled_polygon\s*\(layer "F.Cu"\)\s*\(pts(.*?)\n\t\t\t\)', z, re.S):
            pts = [(float(a), float(b)) for a, b in re.findall(r"\(xy ([-\d.]+) ([-\d.]+)\)", fp.group(1))]
            xs, ys = zip(*pts)
            if max(xs) > reg[0] and min(xs) < reg[2] and max(ys) > reg[1] and min(ys) < reg[3]: fills.append(pts)
    return pads, fps, tracks, vias, fills


def segd(px, py, t):
    dx, dy = t["x2"]-t["x1"], t["y2"]-t["y1"]; LL = dx*dx+dy*dy
    u = 0 if LL == 0 else max(0, min(1, ((px-t["x1"])*dx+(py-t["y1"])*dy)/LL))
    return math.hypot(px-t["x1"]-u*dx, py-t["y1"]-u*dy) - t["w"]/2


def build(name, c):
    L, R, T, B, H, F, TAB = (c[k] for k in ("L", "R", "T", "B", "H", "F", "TAB"))
    W, DP = R - L, B - T
    pads, fps, tracks, vias, fills = load(c["pcb"](), c["region"])

    def clearance(x, y):
        d = [segd(x, y, t) for t in tracks if t["net"] != "GND"]
        d += [math.hypot(max(abs(x-p["x"])-p["w"]/2, 0), max(abs(y-p["y"])-p["h"]/2, 0)) for p in pads if p["net"] != "GND"]
        d += [math.hypot(x-v["x"], y-v["y"])-v["d"]/2 for v in vias]   # don't scrape over any drill
        return min(d)
    paths = [Path(f) for f in fills]
    for i, (x, y) in enumerate(c["spots"], 1):
        assert any(p.contains_point((x, y)) for p in paths), f"{name} spot {i} not on GND fill"
        assert clearance(x, y) >= c["need"], f"{name} spot {i} clearance {clearance(x, y):.2f}"

    walls = dict(top=(L, T, R, T), bottom=(L, B, R, B), left=(L, T, L, B), right=(R, T, R, B))
    cross = []
    for t in tracks:
        if t["net"] == "GND": continue
        for wall, (a, b, cc, d) in walls.items():
            x1, y1, x2, y2 = t["x1"], t["y1"], t["x2"], t["y2"]
            den = (x2-x1)*(d-b)-(y2-y1)*(cc-a)
            if den == 0: continue
            u = ((a-x1)*(d-b)-(b-y1)*(cc-a))/den; v = ((a-x1)*(y2-y1)-(b-y1)*(x2-x1))/den
            if 0 <= u <= 1 and 0 <= v <= 1:
                # patch width along the wall: the trace's footprint on the wall line plus 0.5 mm each side
                horiz = wall in ("top", "bottom"); seg = math.hypot(x2-x1, y2-y1)
                sin = abs((y2-y1) if horiz else (x2-x1))/seg
                cross.append((t["net"], wall, x1+u*(x2-x1), y1+u*(y2-y1), t["w"]/max(sin, 0.3)+1.0))

    # ---- placement drawing ----
    x0, y0, x1, y1 = c["region"]
    fig, ax = plt.subplots(figsize=(12, 12*(y1-y0)/(x1-x0)+0.6), facecolor=BG)
    ax.set_facecolor(BG)
    k = 72/25.4*12/(x1-x0)*0.97           # points per mm on this figure
    for f in fills: ax.add_patch(Polygon(f, closed=True, facecolor="#24283b", edgecolor="#2f3549", lw=0.4))
    for t in tracks:
        col = MUTED if t["net"] == "GND" else (RED if t["net"] in c["red"] else "#3d59a1")
        ax.plot([t["x1"], t["x2"]], [t["y1"], t["y2"]], color=col, lw=t["w"]*k, solid_capstyle="round", zorder=2)
    for p in pads:
        col = "#414868" if p["net"] == "GND" else (RED if p["net"] in c["red"] else "#3d59a1")
        if p["shape"] == "circle": ax.add_patch(Circle((p["x"], p["y"]), p["w"]/2, color=col, zorder=3))
        else: ax.add_patch(Rectangle((p["x"]-p["w"]/2, p["y"]-p["h"]/2), p["w"], p["h"], color=col, zorder=3))
    for v in vias: ax.add_patch(Circle((v["x"], v["y"]), v["d"]/2, facecolor=BG, edgecolor=MUTED, lw=0.8, zorder=4))
    for (a, b, cc, d), text, at in c["outlines"]:
        ax.add_patch(Rectangle((a, b), cc-a, d-b, facecolor="#7aa2f714" if text else "none", edgecolor=BLUE if text else FG,
                               lw=1.5 if text else 0.9, ls="--" if text else ":", zorder=5))
        if text: ax.text(*at, text, color=BLUE, ha="center", fontsize=9, zorder=6)
    for ref, (dx, dy) in c["labels"].items():
        if ref in fps:
            x, y = fps[ref]; ax.text(x+dx, y+dy, ref, color=FG, fontsize=c["label_size"], ha="center", va="center", zorder=7)
    if F: ax.add_patch(Rectangle((L-F, T-F), W+2*F, DP+2*F, facecolor="none", edgecolor=GREEN, lw=1, ls="--", zorder=8))
    ax.add_patch(Rectangle((L, T), W, DP, facecolor="#9ece6a14", edgecolor=GREEN, lw=2.6, zorder=8))
    for wall, at, w, h in c["notches"]:
        yy = T if wall == "top" else B
        ax.add_patch(Rectangle((at-w/2, yy-0.35), w, 0.7, facecolor=BG, edgecolor=GREEN, lw=1.2, zorder=8.5))
    if c["probe"]: ax.add_patch(Circle(c["probe"], 0.75, facecolor="none", edgecolor=GREEN, lw=1.2, zorder=9))
    for net, wall, x, y, span in cross:      # covers the flange outside and 0.6 mm inside the wall
        if wall in ("top", "bottom"):
            yy = y-F-0.3 if wall == "top" else y-0.6
            ax.add_patch(Rectangle((x-span/2, yy), span, F+0.9, facecolor="#bb9af755", edgecolor=PURPLE, lw=1, zorder=9))
        else:
            xx = x-F-0.3 if wall == "left" else x-0.6
            ax.add_patch(Rectangle((xx, y-span/2), F+0.9, span, facecolor="#bb9af755", edgecolor=PURPLE, lw=1, zorder=9))
    r = 0.45 if c["need"] >= 0.5 else 0.22
    lo = 0.95 if r > 0.3 else 0.6
    for i, (x, y) in enumerate(c["spots"], 1):
        ax.add_patch(Circle((x, y), r, color=ORANGE, zorder=10))
        dx, dy = (0, -lo) if y == T else (0, lo+0.05) if y == B else (-lo-0.05, 0) if x == L else (lo+0.05, 0)
        ax.text(x+dx, y+dy, str(i), color=ORANGE, fontsize=8 if r > 0.3 else 7, ha="center", va="center", fontweight="bold", zorder=10)
    for (a, b, cc, d), label, off in c["dims"]:
        ax.annotate("", (a, b), (cc, d), arrowprops=dict(arrowstyle="<->", color=FG, lw=0.8), zorder=11)
        ax.text((a+cc)/2+off[0], (b+d)/2+off[1], label, color=FG, fontsize=8.5, ha="center", va="center",
                bbox=dict(facecolor=BG, edgecolor="none", pad=1), zorder=11)
    ax.set_xlim(x0, x1); ax.set_ylim(y1, y0); ax.set_aspect("equal")
    ax.tick_params(colors=MUTED, labelsize=7)
    for sp in ax.spines.values(): sp.set_color(MUTED)
    ax.set_title(c["title"], color=FG, fontsize=11)
    flange = f"dashed green: {F} mm outward foot flange" if F else "green gap: mouse-hole notch in the wall foot"
    leg = [("solid green: wall line (inside face)", GREEN), (flange, GREEN),
           (f"orange 1-{len(c['spots'])}: scrape mask to bare GND copper, tin, solder", ORANGE),
           ("purple: Kapton patch, a trace passes under the wall", PURPLE),
           ("green circle: 1.5 mm probe hole over TP16" if c["probe"] else "dotted: U1 ESP32-S2 / module outline", GREEN if c["probe"] else FG),
           (f"red: {' / '.join(n.strip('/') for n in c['red'])}", RED)]
    lx, ly = c["legend_at"]
    step = (y1-y0)/42
    for i, (t, col) in enumerate(leg):
        ax.text(lx, ly+i*step, t, color=col, fontsize=8, zorder=12, bbox=dict(facecolor=BG, edgecolor="none", pad=0.5))
    fig.tight_layout()
    fig.savefig(D/f"{name}-placement.svg", facecolor=BG); fig.savefig(D/f"{name}-placement.png", facecolor=BG, dpi=130)
    plt.close(fig)

    # ---- flat pattern, 1:1. Lid at (0,0)-(W,DP), y down; walls fold down along the lid edges. ----
    def wall_rects(ext):          # each wall (plus its flange) as a rectangle in flat coordinates
        return [sbox(0, -ext, W, 0), sbox(W, 0, W+ext, DP), sbox(0, DP, W, DP+ext), sbox(-ext, 0, 0, DP)]
    taper = min(0.6, H*0.15)
    tabs = [SPoly([(W, -H), (W+TAB, -H+taper), (W+TAB, -taper), (W, 0)]), SPoly([(W, DP), (W+TAB, DP+taper), (W+TAB, DP+H-taper), (W, DP+H)]),
            SPoly([(0, DP), (-TAB, DP+taper), (-TAB, DP+H-taper), (0, DP+H)]), SPoly([(0, 0), (-TAB, -taper), (-TAB, -H+taper), (0, -H)])]
    def notch_cuts(grow=0.0):
        cuts = []
        for wall, at, w, h in c["notches"]:
            a = (at - L) if wall in ("top", "bottom") else (at - T)
            hw = w/2 + grow; hh = h + grow
            cuts.append(dict(top=sbox(a-hw, -H-F-1, a+hw, -H+hh), bottom=sbox(a-hw, DP+H-hh, a+hw, DP+H+F+1),
                             left=sbox(-H-F-1, a-hw, -H+hh, a+hw), right=sbox(W+H-hh, a-hw, W+H+F+1, a+hw))[wall])
        return unary_union(cuts) if cuts else None
    copper = unary_union([sbox(0, 0, W, DP)] + wall_rects(H+F) + tabs)
    if c["notches"]: copper = copper.difference(notch_cuts())
    ins = 0.4; e = H - (0.8 if H > 3 else 0.5)          # liner stops short of the wall foot
    kap = unary_union([sbox(ins, ins, W-ins, DP-ins), sbox(ins, -e, W-ins, ins), sbox(W-ins, ins, W+e, DP-ins),
                       sbox(ins, DP-ins, W-ins, DP+e), sbox(-e, ins, ins, DP-ins)])
    if c["notches"]: kap = kap.difference(notch_cuts(0.3))
    folds_down = [((0, 0), (W, 0)), ((W, 0), (W, DP)), ((0, DP), (W, DP)), ((0, 0), (0, DP)),
                  ((W, -H), (W, 0)), ((W, DP), (W, DP+H)), ((0, DP), (0, DP+H)), ((0, -H), (0, 0))]
    folds_out = [((0, -H), (W, -H)), ((W+H, 0), (W+H, DP)), ((0, DP+H), (W, DP+H)), ((-H, 0), (-H, DP))] if F else []

    def draw_poly(ax, g, ox, oy, **kw):
        for part in getattr(g, "geoms", [g]):
            ax.add_patch(Polygon([(ox+x, oy+y) for x, y in part.exterior.coords], closed=True, **kw))
            for hole in part.interiors:
                ax.add_patch(Polygon([(ox+x, oy+y) for x, y in hole.coords], closed=True, facecolor="white", edgecolor="black", lw=0.5))

    fig = plt.figure(figsize=(8.5, 11))
    ax = fig.add_axes([0, 0, 1, 1]); ax.set_xlim(0, 215.9); ax.set_ylim(279.4, 0); ax.axis("off")
    def place(ox, oy, title, kapton=False):
        if not kapton:
            draw_poly(ax, copper, ox, oy, facecolor="#f3d9b1", edgecolor="black", lw=0.6)
            for (a, b) in folds_down: ax.plot([ox+a[0], ox+b[0]], [oy+a[1], oy+b[1]], color="#c0392b", lw=0.6, ls=(0, (3, 1.5)))
            for (a, b) in folds_out: ax.plot([ox+a[0], ox+b[0]], [oy+a[1], oy+b[1]], color="#2471a3", lw=0.6, ls=(0, (1, 1)))
            if c["probe"]:
                ax.add_patch(Circle((ox+c["probe"][0]-L, oy+c["probe"][1]-T), 0.75, facecolor="white", edgecolor="black", lw=0.5))
            fs = 5.5 if H > 3 else 4.5
            ax.text(ox+W/2, oy+DP/2, c["lid_label"], fontsize=fs, ha="center", va="center")
            if H > 3:
                ax.text(ox+W/2, oy-H/2, c["wall_labels"][0], fontsize=fs, ha="center", va="center")
                ax.text(ox+W/2, oy+DP+H/2, c["wall_labels"][1], fontsize=fs, ha="center", va="center")
            else:
                ax.text(ox+W/2, oy-H-F-1.2, "^ " + c["wall_labels"][0], fontsize=fs, ha="center", va="center")
                ax.text(ox+W/2, oy+DP+H+F+1.2, "v " + c["wall_labels"][1], fontsize=fs, ha="center", va="center")
        else:
            draw_poly(ax, kap, ox, oy, facecolor="#f5b041", edgecolor="black", lw=0.6)
            if c["probe"]:
                ax.add_patch(Circle((ox+c["probe"][0]-L, oy+c["probe"][1]-T), 1.0, facecolor="white", edgecolor="black", lw=0.5))
            ax.text(ox+W/2, oy+DP/2, "Kapton liner\n(inside face)", fontsize=5.5 if H > 3 else 4.5, ha="center", va="center")
        ax.text(ox+W/2, oy-H-F-(4 if H > 3 else 3.5), title, fontsize=8, ha="center", fontweight="bold")
    place(30, 40, "COPPER (cut on black)"); place(118, 40, "KAPTON LINER", kapton=True)
    place(30, 112, "COPPER (spare)"); place(118, 112, "KAPTON (spare)", kapton=True)
    ax.plot([20, 70], [170, 170], color="black", lw=1)
    for x in range(20, 71, 10): ax.plot([x, x], [168.5, 171.5], color="black", lw=0.8)
    ax.text(45, 175, "50 mm: measure this after printing (print at 100 %, no 'fit to page')", fontsize=7, ha="center")
    for i, t in enumerate(c["notes"]): ax.text(20, 190+i*5.2, t, fontsize=6.8, family="monospace")
    fig.savefig(D/f"{name}-flat-1to1.pdf"); fig.savefig(D/f"{name}-flat-1to1.svg"); fig.savefig(D/f"{name}-flat-preview.png", dpi=110)
    plt.close(fig)

    bx0, by0, bx1, by1 = copper.bounds
    print(f"{name}: box {W:.1f} x {DP:.1f} x {H} mm; net {bx1-bx0:.1f} x {by1-by0:.1f} mm; {len(c['spots'])} spots")
    for cr in cross: print(f"  kapton patch: {cr[0]} {cr[1]} ({cr[2]:.1f}, {cr[3]:.1f}) {cr[4]:.1f} mm wide")


for name in sys.argv[1:] or TARGETS:
    build(name, TARGETS[name])
