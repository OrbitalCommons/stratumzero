#!/usr/bin/env python3
"""
Binary Orrery Ornament — Parametric Laser-Cut & Engrave SVG Generator.

Generates matched LightBurn-ready SVG files for a two-layer circular celestial
ornament featuring two binary stars on intersecting orbits and a central ringed
planet, framed by symmetric spiral swirls:

  1. <prefix>_wood_back.svg           3-layer wood backing (Black Fill, Blue Score, Red Cut)
  2. <prefix>_wood_cut_only.svg       Cut-only wood blank (Red Cut)
  3. <prefix>_paper_front.svg         Boolean-unioned front papercut (Red Cut + Blue optional labels)
  4. <prefix>_paper_front_cut_only.svg Pure front papercut (Red Cut, no front labels)

Requires: Python 3.9+ (stdlib only) and Inkscape 1.2+ on PATH.
"""
from __future__ import annotations

import argparse
import html
import math
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from dataclasses import dataclass
from pathlib import Path

REF_RADIUS = 36.75  # Reference circle radius (mm) for 73.5 mm design proportions
PX_PER_MM = 96.0 / 25.4


@dataclass(frozen=True)
class Geometry:
    box_w: float
    box_h: float
    cx: float
    cy: float
    r_outer: float
    r_inner: float
    r_mid: float
    rim_w: float
    r_bail: float
    r_hole: float
    d_bail: float
    bail_cy_upright: float
    rotate_deg: float
    scale: float
    min_bridge: float

    def w(self, ref_mm: float) -> float:
        """Scale a structural bridge/stroke width while honoring min_bridge floor."""
        return max(self.min_bridge, ref_mm * self.scale)

    def s(self, ref_mm: float) -> float:
        """Scale a coordinate/radius linearly from the reference design."""
        return ref_mm * self.scale


def compute_geometry(
    box_mm: float,
    diameter_mm: float | None,
    rotate_deg: float,
    margin_mm: float,
    hole_mm: float,
    min_bridge_mm: float,
) -> Geometry:
    r_hole = hole_mm / 2.0
    # Solid wall around hanging hole scales gently, minimum 2.4 mm for wood durability
    bail_wall = max(2.4, 2.7 * ((diameter_mm / 73.5) if diameter_mm else (box_mm / 75.0)))
    r_bail = r_hole + bail_wall
    bail_center_offset_ratio = 2.0 / REF_RADIUS  # bail center sits slightly outside circle rim

    if diameter_mm is not None:
        r_outer = diameter_mm / 2.0
        d_bail = r_outer * (1.0 + bail_center_offset_ratio)
        # Compute a tight canvas around the rotated silhouette + margin
        rad = math.radians(rotate_deg)
        bail_dx = d_bail * math.sin(rad)
        bail_dy = -d_bail * math.cos(rad)
        min_x = min(-r_outer, bail_dx - r_bail)
        max_x = max(r_outer, bail_dx + r_bail)
        min_y = min(-r_outer, bail_dy - r_bail)
        max_y = max(r_outer, bail_dy + r_bail)
        box_w = (max_x - min_x) + 2.0 * margin_mm
        box_h = (max_y - min_y) + 2.0 * margin_mm
        cx = -min_x + margin_mm
        cy = -min_y + margin_mm
    else:
        # Fit maximum circle inside a square box_mm x box_mm with margin_mm on all sides
        # Check whether the rotated bail protrudes past the circle's axis-aligned bounding box
        rad = math.radians(rotate_deg)
        # Maximum x or y reach of bail center relative to circle center:
        #   reach_x(R) = |sin(rad)| * R*(1+k) + r_bail
        #   reach_y(R) = |cos(rad)| * R*(1+k) + r_bail
        # We require max(R, reach_x(R)) <= half_avail and max(R, reach_y(R)) <= half_avail
        half_avail = (box_mm / 2.0) - margin_mm
        if half_avail <= r_bail + 5.0:
            raise ValueError(f"--box-mm ({box_mm}) is too small for margin ({margin_mm}) and bail.")
        k = bail_center_offset_ratio
        # Symmetric centered placement: circle center at (box_mm/2, box_mm/2) when corner-nested;
        # if upright (or near-cardinal), shift center along axis to maximize diameter!
        # General exact max R fitting inside [margin, box - margin]^2:
        # Width needed  = max(R, -bail_dx + r_bail) + max(R, bail_dx + r_bail) <= box_mm - 2*margin
        # Height needed = max(R, -bail_dy + r_bail) + max(R, bail_dy + r_bail) <= box_mm - 2*margin
        avail = box_mm - 2.0 * margin_mm
        lo, hi = 5.0, avail / 2.0
        for _ in range(60):
            mid = 0.5 * (lo + hi)
            db = mid * (1.0 + k)
            bdx = db * math.sin(rad)
            bdy = -db * math.cos(rad)
            need_w = max(mid, -bdx + r_bail) + max(mid, bdx + r_bail)
            need_h = max(mid, -bdy + r_bail) + max(mid, bdy + r_bail)
            if need_w <= avail and need_h <= avail:
                lo = mid
            else:
                hi = mid
        r_outer = round(lo, 3)
        d_bail = r_outer * (1.0 + k)
        bdx = d_bail * math.sin(rad)
        bdy = -d_bail * math.cos(rad)
        min_x = min(-r_outer, bdx - r_bail)
        max_x = max(r_outer, bdx + r_bail)
        min_y = min(-r_outer, bdy - r_bail)
        max_y = max(r_outer, bdy + r_bail)
        box_w = box_mm
        box_h = box_mm
        cx = (box_w - (max_x - min_x)) / 2.0 - min_x
        cy = (box_h - (max_y - min_y)) / 2.0 - min_y

    scale = r_outer / REF_RADIUS
    rim_w = max(min_bridge_mm * 1.8, 4.6 * scale)
    r_inner = r_outer - rim_w
    r_mid = 0.5 * (r_outer + r_inner)
    return Geometry(
        box_w=box_w,
        box_h=box_h,
        cx=cx,
        cy=cy,
        r_outer=r_outer,
        r_inner=r_inner,
        r_mid=r_mid,
        rim_w=rim_w,
        r_bail=r_bail,
        r_hole=r_hole,
        d_bail=d_bail,
        bail_cy_upright=cy - d_bail,
        rotate_deg=rotate_deg,
        scale=scale,
        min_bridge=min_bridge_mm,
    )


def star_points(cx: float, cy: float, r_outer: float, r_inner: float, n: int = 5, rot_deg: float = -90.0) -> str:
    pts = []
    for i in range(2 * n):
        r = r_outer if i % 2 == 0 else r_inner
        a = math.radians(rot_deg + i * (180.0 / n))
        pts.append(f"{cx + r * math.cos(a):.3f},{cy + r * math.sin(a):.3f}")
    return " ".join(pts)


def circle_with_bail_path_upright(g: Geometry) -> str:
    y_rel = (g.r_bail**2 - g.r_outer**2 - g.d_bail**2) / (2.0 * g.d_bail)
    x_rel = math.sqrt(max(0.0, g.r_outer**2 - y_rel**2))
    lx, ly = g.cx - x_rel, g.cy + y_rel
    rx, ry = g.cx + x_rel, g.cy + y_rel
    return (
        f"M {lx:.3f},{ly:.3f} "
        f"A {g.r_bail:.3f},{g.r_bail:.3f} 0 1,1 {rx:.3f},{ry:.3f} "
        f"A {g.r_outer:.3f},{g.r_outer:.3f} 0 1,1 {lx:.3f},{ly:.3f} Z"
    )


def fit_font_size(text: str, base_size: float, ref_chars: int, min_factor: float = 0.62) -> float:
    """Gently shrink font size if a user supplies longer text than the reference width."""
    n = max(1, len(text.strip()))
    if n <= ref_chars:
        return base_size
    factor = max(min_factor, ref_chars / float(n))
    return base_size * factor


def run_inkscape(args: list[str]) -> None:
    proc = subprocess.run(["inkscape", *args], capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"Inkscape failed ({proc.returncode}):\n{proc.stderr.strip()}")


def build_wood_svgs(
    g: Geometry,
    star_left: str,
    star_right: str,
    planet: str,
    line1: str,
    line2: str,
    summary: str,
    footer: str,
    out_dir: Path,
    prefix: str,
    tmp_dir: Path,
) -> tuple[Path, Path, str]:
    outer_d = circle_with_bail_path_upright(g)

    gx, gy = g.cx, g.cy - g.s(17.3)
    s_left = star_points(gx - g.s(9.2), gy - g.s(3.3), g.s(1.95), g.s(0.80))
    s_right = star_points(gx + g.s(9.2), gy + g.s(3.3), g.s(1.95), g.s(0.80))

    esc_left = html.escape(star_left)
    esc_right = html.escape(star_right)
    esc_planet = html.escape(planet)
    esc_line1 = html.escape(line1)
    esc_line2 = html.escape(line2)
    esc_summary = html.escape(summary)
    esc_footer = html.escape(footer)

    glyph_lbl_sz = fit_font_size(max(star_left, star_right, planet, key=len), g.s(2.25), 3)
    quote_sz = fit_font_size(max(line1, line2, key=len), g.s(6.0), 18)
    summary_sz = fit_font_size(summary, g.s(4.5), 15) if summary else 0.0
    footer_sz = fit_font_size(footer, g.s(3.5), 18) if footer else 0.0

    # If line2 is empty, center line1 vertically in the quote band
    if line2.strip():
        quote_block = f"""
      <text x="{g.cx:.3f}" y="{g.cy + g.s(1.0):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line1}</text>
      <text x="{g.cx:.3f}" y="{g.cy + g.s(8.2):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line2}</text>"""
    else:
        quote_block = f"""
      <text x="{g.cx:.3f}" y="{g.cy + g.s(5.0):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line1}</text>"""

    summary_block = ""
    if summary.strip():
        summary_block = f"""
      <text x="{g.cx:.3f}" y="{g.cy + g.s(19.3):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{summary_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.9):.3f}">{esc_summary}</text>"""

    footer_block = ""
    if footer.strip():
        footer_y = g.cy + g.s(25.0 if summary.strip() else 20.5)
        footer_block = f"""
      <text x="{g.cx:.3f}" y="{footer_y:.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{footer_sz:.3f}" font-style="italic" letter-spacing="{g.s(0.25):.3f}">{esc_footer}</text>"""

    has_lower = bool(summary.strip() or footer.strip())
    divider_dot = (
        f'<circle cx="{g.cx:.3f}" cy="{g.cy + g.s(12.8):.3f}" r="{g.s(0.65):.3f}" fill="#000000"/>'
        if has_lower
        else ""
    )
    divider_lines = (
        f"""
      <line x1="{g.cx - g.s(15.8):.3f}" y1="{g.cy + g.s(12.8):.3f}" x2="{g.cx - g.s(2.2):.3f}" y2="{g.cy + g.s(12.8):.3f}"/>
      <line x1="{g.cx + g.s(2.2):.3f}" y1="{g.cy + g.s(12.8):.3f}" x2="{g.cx + g.s(15.8):.3f}" y2="{g.cy + g.s(12.8):.3f}"/>"""
        if has_lower
        else ""
    )

    rot_attr = f' transform="rotate({g.rotate_deg:.3f} {g.cx:.3f} {g.cy:.3f})"' if abs(g.rotate_deg) > 1e-6 else ""

    raw_svg = f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <!--
    Binary Orrery Wood Backing ({g.r_outer * 2:.1f} mm circle, rot {g.rotate_deg:.1f} deg)
    LightBurn Layers (place wood BACK-SIDE UP):
      BLACK (#000000) = Fill Engrave (closed shapes)
      BLUE  (#0000ff) = Line Score (light vector line)
      RED   (#ff0000) = Cut ({g.r_hole * 2:.1f} mm hole + single unioned outer contour)
  -->
  <g{rot_attr}>
    <g id="ENGRAVE_FILL_BACK">
      <circle cx="{gx:.3f}" cy="{gy:.3f}" r="{g.s(2.0):.3f}" fill="#000000"/>
      <polygon points="{s_left}" fill="#000000"/>
      <polygon points="{s_right}" fill="#000000"/>

      <text x="{gx - g.s(15.6):.3f}" y="{gy - g.s(6.2):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.25):.3f}">{esc_left}</text>
      <text x="{gx + g.s(15.6):.3f}" y="{gy + g.s(7.6):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.25):.3f}">{esc_right}</text>
      <text x="{gx:.3f}" y="{gy + g.s(8.9):.3f}" text-anchor="middle" fill="#000000"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.25):.3f}">{esc_planet}</text>
      {quote_block}
      {divider_dot}
      {summary_block}
      {footer_block}
    </g>

    <g id="SCORE_LINE_BACK" fill="none" stroke="#0000ff" stroke-width="0.28">
      <circle cx="{g.cx:.3f}" cy="{g.cy:.3f}" r="{g.r_outer - g.s(3.0):.3f}"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(12.4):.3f}" ry="{g.s(5.0):.3f}" transform="rotate(-26 {gx:.3f} {gy:.3f})"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(12.4):.3f}" ry="{g.s(5.0):.3f}" transform="rotate(26 {gx:.3f} {gy:.3f})"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(4.3):.3f}" ry="{g.s(1.15):.3f}" transform="rotate(-20 {gx:.3f} {gy:.3f})"/>
      {divider_lines}
    </g>

    <g id="CUT_OUTLINE" fill="none" stroke="#ff0000" stroke-width="0.18">
      <circle cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_hole:.3f}"/>
      <path d="{outer_d}"/>
    </g>
  </g>
</svg>
"""
    raw_path = tmp_dir / "wood_raw.svg"
    wood_full = out_dir / f"{prefix}_wood_back.svg"
    wood_cut = out_dir / f"{prefix}_wood_cut_only.svg"
    raw_path.write_text(raw_svg, encoding="utf-8")

    run_inkscape([str(raw_path), "--export-plain-svg", "--export-text-to-path", f"--export-filename={wood_full}"])

    wood_cut.write_text(
        f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <g id="CUT_OUTLINE"{rot_attr} fill="none" stroke="#ff0000" stroke-width="0.18">
    <circle cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_hole:.3f}"/>
    <path d="{outer_d}"/>
  </g>
</svg>
""",
        encoding="utf-8",
    )
    return wood_full, wood_cut, outer_d


def build_paper_svgs(
    g: Geometry,
    star_left: str,
    star_right: str,
    planet: str,
    out_dir: Path,
    prefix: str,
    tmp_dir: Path,
) -> tuple[Path, Path, str]:
    center_x, center_y = g.cx, g.cy
    planet_cx, planet_cy = g.cx, g.cy - g.s(1.35)

    left_x, left_y = g.cx - g.s(20.6), g.cy - g.s(9.4)
    left_star = star_points(left_x, left_y - g.s(0.95), g.s(4.35), g.s(1.75))

    right_x, right_y = g.cx + g.s(20.6), g.cy + g.s(9.4)
    right_star = star_points(right_x, right_y - g.s(0.95), g.s(4.35), g.s(1.75))

    # Step 1: Union all positive paper geometry
    pos_svg = f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <circle id="st_rim" cx="{g.cx:.3f}" cy="{g.cy:.3f}" r="{g.r_mid:.3f}" fill="none" stroke="#2a3491" stroke-width="{g.rim_w:.3f}"/>

  <line id="st_v" x1="{g.cx:.3f}" y1="{g.cy - g.r_mid:.3f}" x2="{g.cx:.3f}" y2="{g.cy + g.r_mid:.3f}"
        fill="none" stroke="#2a3491" stroke-width="{g.w(1.8):.3f}"/>
  <line id="st_h" x1="{g.cx - g.r_mid:.3f}" y1="{g.cy:.3f}" x2="{g.cx + g.r_mid:.3f}" y2="{g.cy:.3f}"
        fill="none" stroke="#2a3491" stroke-width="{g.w(1.8):.3f}"/>

  <ellipse id="st_orb1" cx="{g.cx:.3f}" cy="{g.cy:.3f}" rx="{g.s(30.7):.3f}" ry="{g.s(12.1):.3f}"
           transform="rotate(-30 {g.cx:.3f} {g.cy:.3f})" fill="none" stroke="#2a3491" stroke-width="{g.w(2.4):.3f}"/>
  <ellipse id="st_orb2" cx="{g.cx:.3f}" cy="{g.cy:.3f}" rx="{g.s(30.7):.3f}" ry="{g.s(12.1):.3f}"
           transform="rotate(30 {g.cx:.3f} {g.cy:.3f})" fill="none" stroke="#2a3491" stroke-width="{g.w(2.4):.3f}"/>

  <circle id="st_halo" cx="{g.cx:.3f}" cy="{g.cy:.3f}" r="{g.s(14.1):.3f}" fill="none" stroke="#2a3491" stroke-width="{g.w(1.75):.3f}"/>

  <path id="st_spiral_bl"
        d="M {g.cx - g.s(24.6):.3f},{g.cy + g.s(24.6):.3f} C {g.cx - g.s(19.0):.3f},{g.cy + g.s(18.2):.3f} {g.cx - g.s(10.7):.3f},{g.cy + g.s(19.2):.3f} {g.cx - g.s(10.7):.3f},{g.cy + g.s(23.8):.3f} C {g.cx - g.s(10.7):.3f},{g.cy + g.s(27.3):.3f} {g.cx - g.s(15.3):.3f},{g.cy + g.s(28.4):.3f} {g.cx - g.s(16.5):.3f},{g.cy + g.s(25.3):.3f} C {g.cx - g.s(17.3):.3f},{g.cy + g.s(23.3):.3f} {g.cx - g.s(15.0):.3f},{g.cy + g.s(22.1):.3f} {g.cx - g.s(13.9):.3f},{g.cy + g.s(23.5):.3f}"
        fill="none" stroke="#2a3491" stroke-width="{g.w(2.1):.3f}" stroke-linecap="round"/>
  <path id="st_spiral_tr"
        d="M {g.cx + g.s(24.6):.3f},{g.cy - g.s(24.6):.3f} C {g.cx + g.s(19.0):.3f},{g.cy - g.s(18.2):.3f} {g.cx + g.s(10.7):.3f},{g.cy - g.s(19.2):.3f} {g.cx + g.s(10.7):.3f},{g.cy - g.s(23.8):.3f} C {g.cx + g.s(10.7):.3f},{g.cy - g.s(27.3):.3f} {g.cx + g.s(15.3):.3f},{g.cy - g.s(28.4):.3f} {g.cx + g.s(16.5):.3f},{g.cy - g.s(25.3):.3f} C {g.cx + g.s(17.3):.3f},{g.cy - g.s(23.3):.3f} {g.cx + g.s(15.0):.3f},{g.cy - g.s(22.1):.3f} {g.cx + g.s(13.9):.3f},{g.cy - g.s(23.5):.3f}"
        fill="none" stroke="#2a3491" stroke-width="{g.w(2.1):.3f}" stroke-linecap="round"/>

  <circle id="f_bail"   cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_bail:.3f}" fill="#2a3491"/>
  <circle id="f_left"   cx="{left_x:.3f}" cy="{left_y:.3f}" r="{g.s(7.4):.3f}" fill="#2a3491"/>
  <circle id="f_right"  cx="{right_x:.3f}" cy="{right_y:.3f}" r="{g.s(7.4):.3f}" fill="#2a3491"/>
  <circle id="f_planet" cx="{center_x:.3f}" cy="{center_y:.3f}" r="{g.s(11.0):.3f}" fill="#2a3491"/>
</svg>
"""
    pos_in = tmp_dir / "paper_pos_in.svg"
    pos_out = tmp_dir / "paper_pos_out.svg"
    pos_in.write_text(pos_svg, encoding="utf-8")

    stroke_ids = "st_rim,st_v,st_h,st_orb1,st_orb2,st_halo,st_spiral_bl,st_spiral_tr"
    actions_pos = ";".join(
        [
            f"select-by-id:{stroke_ids}",
            "object-stroke-to-path",
            "select-clear",
            "select-all",
            "path-union",
            f"export-filename:{pos_out}",
            "export-plain-svg",
            "export-do",
        ]
    )
    run_inkscape([str(pos_in), f"--actions={actions_pos}"])

    ns = {"svg": "http://www.w3.org/2000/svg"}
    pos_paths = ET.parse(pos_out).getroot().findall(".//svg:path", ns)
    if len(pos_paths) != 1:
        raise RuntimeError(f"Expected 1 positive union path from Inkscape, got {len(pos_paths)}")
    pos_d = pos_paths[0].attrib["d"]

    # Step 2: Union all cutout holes & subtract from positive body
    diff_svg = f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <path id="positive_body" d="{pos_d}" fill="#2a3491"/>
  <circle  id="h_bail"  cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_hole:.3f}" fill="#ff0000"/>
  <polygon id="h_left"  points="{left_star}" fill="#ff0000"/>
  <polygon id="h_right" points="{right_star}" fill="#ff0000"/>
  <circle  id="h_orb"   cx="{planet_cx:.3f}" cy="{planet_cy:.3f}" r="{g.s(4.25):.3f}" fill="#ff0000"/>
  <ellipse id="h_ring"  cx="{planet_cx:.3f}" cy="{planet_cy:.3f}" rx="{g.s(9.0):.3f}" ry="{g.s(1.65):.3f}"
           transform="rotate(-18 {planet_cx:.3f} {planet_cy:.3f})" fill="#ff0000"/>
</svg>
"""
    diff_in = tmp_dir / "paper_diff_in.svg"
    diff_out = tmp_dir / "paper_diff_out.svg"
    diff_in.write_text(diff_svg, encoding="utf-8")

    actions_diff = ";".join(
        [
            "select-by-id:h_bail,h_left,h_right,h_orb,h_ring",
            "path-union",
            "select-clear",
            "select-all",
            "path-difference",
            f"export-filename:{diff_out}",
            "export-plain-svg",
            "export-do",
        ]
    )
    run_inkscape([str(diff_in), f"--actions={actions_diff}"])

    final_paths = ET.parse(diff_out).getroot().findall(".//svg:path", ns)
    if len(final_paths) != 1:
        raise RuntimeError(f"Expected 1 unioned cut path from Inkscape, got {len(final_paths)}")
    cobalt_d_upright = final_paths[0].attrib["d"]

    esc_left = html.escape(star_left)
    esc_right = html.escape(star_right)
    esc_planet = html.escape(planet)

    left_sz = fit_font_size(star_left, g.s(2.15), 3)
    right_sz = fit_font_size(star_right, g.s(2.15), 3)
    planet_sz = fit_font_size(planet, g.s(2.65), 3)
    rot_attr = f' transform="rotate({g.rotate_deg:.3f} {g.cx:.3f} {g.cy:.3f})"' if abs(g.rotate_deg) > 1e-6 else ""

    raw_final = f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <!--
    Binary Orrery Front Papercut ({g.r_outer * 2:.1f} mm circle, rot {g.rotate_deg:.1f} deg)
    LightBurn Layers:
      BLUE (#0000ff) = Optional light etch/score for star & planet labels
      RED  (#ff0000) = Single cleanly boolean-unioned cut compound path
  -->
  <g{rot_attr}>
    <g id="STAR_LABELS_OPTIONAL_ETCH">
      <text x="{left_x:.3f}" y="{left_y + g.s(5.35):.3f}" text-anchor="middle" fill="#0000ff"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{left_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.3):.3f}">{esc_left}</text>
      <text x="{right_x:.3f}" y="{right_y + g.s(5.35):.3f}" text-anchor="middle" fill="#0000ff"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{right_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.3):.3f}">{esc_right}</text>
      <text x="{center_x:.3f}" y="{center_y + g.s(7.7):.3f}" text-anchor="middle" fill="#0000ff"
            font-family="Georgia, 'Liberation Serif', 'DejaVu Serif', serif" font-size="{planet_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.35):.3f}">{esc_planet}</text>
    </g>
    <g id="PAPER_CUT_PATHS">
      <path d="{cobalt_d_upright}" fill="none" stroke="#ff0000" stroke-width="0.18"/>
    </g>
  </g>
</svg>
"""
    raw_p = tmp_dir / "paper_final_raw.svg"
    paper_full = out_dir / f"{prefix}_paper_front.svg"
    paper_cut = out_dir / f"{prefix}_paper_front_cut_only.svg"
    raw_p.write_text(raw_final, encoding="utf-8")

    run_inkscape([str(raw_p), "--export-plain-svg", "--export-text-to-path", f"--export-filename={paper_full}"])

    paper_cut.write_text(
        f"""<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{g.box_w:.3f}mm" height="{g.box_h:.3f}mm" viewBox="0 0 {g.box_w:.3f} {g.box_h:.3f}">
  <g id="PAPER_CUT_PATHS"{rot_attr}>
    <path d="{cobalt_d_upright}" fill="none" stroke="#ff0000" stroke-width="0.18"/>
  </g>
</svg>
""",
        encoding="utf-8",
    )
    return paper_full, paper_cut, cobalt_d_upright


def build_preview_png(
    g: Geometry,
    outer_d: str,
    cobalt_d_upright: str,
    star_left: str,
    star_right: str,
    planet: str,
    line1: str,
    line2: str,
    summary: str,
    footer: str,
    out_dir: Path,
    prefix: str,
    tmp_dir: Path,
) -> Path:
    left_x, left_y = g.cx - g.s(20.6), g.cy - g.s(9.4)
    right_x, right_y = g.cx + g.s(20.6), g.cy + g.s(9.4)
    gx, gy = g.cx, g.cy - g.s(17.3)
    s_left = star_points(gx - g.s(9.2), gy - g.s(3.3), g.s(1.95), g.s(0.80))
    s_right = star_points(gx + g.s(9.2), gy + g.s(3.3), g.s(1.95), g.s(0.80))

    esc_left = html.escape(star_left)
    esc_right = html.escape(star_right)
    esc_planet = html.escape(planet)
    esc_line1 = html.escape(line1)
    esc_line2 = html.escape(line2)
    esc_summary = html.escape(summary)
    esc_footer = html.escape(footer)

    glyph_lbl_sz = fit_font_size(max(star_left, star_right, planet, key=len), g.s(2.25), 3)
    quote_sz = fit_font_size(max(line1, line2, key=len), g.s(6.0), 18)
    summary_sz = fit_font_size(summary, g.s(4.5), 15) if summary else 0.0
    footer_sz = fit_font_size(footer, g.s(3.5), 18) if footer else 0.0
    left_sz = fit_font_size(star_left, g.s(2.15), 3)
    right_sz = fit_font_size(star_right, g.s(2.15), 3)
    planet_sz = fit_font_size(planet, g.s(2.65), 3)

    rot_attr = f' transform="rotate({g.rotate_deg:.3f} {g.cx:.3f} {g.cy:.3f})"' if abs(g.rotate_deg) > 1e-6 else ""

    # Fit box_w x box_h cleanly into a 270x270 px preview frame
    sc = min(270.0 / g.box_w, 270.0 / g.box_h)
    ox1 = 188.0 - 0.5 * g.box_w * sc
    oy1 = 252.0 - 0.5 * g.box_h * sc
    ox2 = 540.0 - 0.5 * g.box_w * sc
    oy2 = oy1

    # Fit upright ornament (width 2*r_outer, height r_outer + d_bail + r_bail) into panel 3
    up_w = 2.0 * g.r_outer
    up_h = g.r_outer + g.d_bail + g.r_bail
    sc_up = min(255.0 / up_w, 260.0 / up_h)
    up_cx_local = g.cx
    up_cy_local = 0.5 * ((g.cy - g.d_bail - g.r_bail) + (g.cy + g.r_outer))
    ox3 = 892.0 - up_cx_local * sc_up
    oy3 = 252.0 - up_cy_local * sc_up

    has_lower = bool(summary.strip() or footer.strip())
    back_quote = (
        f"""
        <text x="{g.cx:.3f}" y="{g.cy + g.s(1.0):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line1}</text>
        <text x="{g.cx:.3f}" y="{g.cy + g.s(8.2):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line2}</text>"""
        if line2.strip()
        else f"""
        <text x="{g.cx:.3f}" y="{g.cy + g.s(5.0):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{quote_sz:.3f}" font-style="italic">{esc_line1}</text>"""
    )
    back_div = (
        f"""
        <line x1="{g.cx - g.s(15.8):.3f}" y1="{g.cy + g.s(12.8):.3f}" x2="{g.cx - g.s(2.2):.3f}" y2="{g.cy + g.s(12.8):.3f}" stroke="#5a3d1c" stroke-width="0.28"/>
        <circle cx="{g.cx:.3f}" cy="{g.cy + g.s(12.8):.3f}" r="{g.s(0.65):.3f}" fill="#3b250e"/>
        <line x1="{g.cx + g.s(2.2):.3f}" y1="{g.cy + g.s(12.8):.3f}" x2="{g.cx + g.s(15.8):.3f}" y2="{g.cy + g.s(12.8):.3f}" stroke="#5a3d1c" stroke-width="0.28"/>"""
        if has_lower
        else ""
    )
    back_summary = (
        f'<text x="{g.cx:.3f}" y="{g.cy + g.s(19.3):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{summary_sz:.3f}" font-weight="bold" letter-spacing="{g.s(0.9):.3f}">{esc_summary}</text>'
        if summary.strip()
        else ""
    )
    back_footer = (
        f'<text x="{g.cx:.3f}" y="{g.cy + g.s(25.0 if summary.strip() else 20.5):.3f}" text-anchor="middle" fill="#5e3f1d" font-family="Georgia, serif" font-size="{footer_sz:.3f}" font-style="italic">{esc_footer}</text>'
        if footer.strip()
        else ""
    )

    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1080 436" width="1080" height="436">
  <defs>
    <radialGradient id="goldBack" cx="44%" cy="38%" r="65%">
      <stop offset="0%" stop-color="#fff3c4"/>
      <stop offset="45%" stop-color="#e3bc59"/>
      <stop offset="85%" stop-color="#c39634"/>
      <stop offset="100%" stop-color="#9e721e"/>
    </radialGradient>
    <linearGradient id="cobaltPaper" x1="15%" y1="10%" x2="85%" y2="90%">
      <stop offset="0%" stop-color="#3743ab"/>
      <stop offset="55%" stop-color="#2a3491"/>
      <stop offset="100%" stop-color="#212a78"/>
    </linearGradient>
    <linearGradient id="birchWood" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#e5caa0"/>
      <stop offset="50%" stop-color="#d0aa79"/>
      <stop offset="100%" stop-color="#b88f5c"/>
    </linearGradient>
  </defs>

  <rect width="1080" height="436" fill="#1a1b26"/>
  <text x="540" y="36" text-anchor="middle" fill="#c0caf5" font-family="Georgia, serif" font-size="22" font-weight="bold">Binary Orrery Ornament · {g.r_outer * 2:.1f} mm Circle ({g.rotate_deg:.0f}° Stock Fit)</text>
  <text x="540" y="58" text-anchor="middle" fill="#7aa2f7" font-family="system-ui, sans-serif" font-size="12.5">Canvas: {g.box_w:.1f} × {g.box_h:.1f} mm · Hole: {g.r_hole * 2:.1f} mm · Min bridge: {g.min_bridge:.2f} mm</text>

  <!-- PANEL 1: WOOD BACK -->
  <rect x="24" y="76" width="328" height="340" rx="14" fill="#212333" stroke="#363b54" stroke-width="1.2"/>
  <text x="188" y="101" text-anchor="middle" fill="#9ece6a" font-family="system-ui, sans-serif" font-size="11.5" font-weight="bold" letter-spacing="1.1">1. WOOD BACK ({g.box_w:.0f}×{g.box_h:.0f} MM)</text>
  <g transform="translate({ox1:.2f}, {oy1:.2f}) scale({sc:.4f})">
    <rect x="0" y="0" width="{g.box_w:.3f}" height="{g.box_h:.3f}" fill="#181a24" stroke="#565f89" stroke-width="0.45" stroke-dasharray="2.0,1.5"/>
    <g{rot_attr}>
      <path d="{outer_d}" fill="url(#birchWood)" stroke="#f7768e" stroke-width="0.45"/>
      <circle cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_hole:.3f}" fill="#181a24" stroke="#f7768e" stroke-width="0.45"/>
      <circle cx="{g.cx:.3f}" cy="{g.cy:.3f}" r="{g.r_outer - g.s(3.0):.3f}" fill="none" stroke="#5a3d1c" stroke-width="0.28"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(12.4):.3f}" ry="{g.s(5.0):.3f}" transform="rotate(-26 {gx:.3f} {gy:.3f})" fill="none" stroke="#5a3d1c" stroke-width="0.28"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(12.4):.3f}" ry="{g.s(5.0):.3f}" transform="rotate(26 {gx:.3f} {gy:.3f})" fill="none" stroke="#5a3d1c" stroke-width="0.28"/>
      <ellipse cx="{gx:.3f}" cy="{gy:.3f}" rx="{g.s(4.3):.3f}" ry="{g.s(1.15):.3f}" transform="rotate(-20 {gx:.3f} {gy:.3f})" fill="none" stroke="#3b250e" stroke-width="0.34"/>
      <circle cx="{gx:.3f}" cy="{gy:.3f}" r="{g.s(2.0):.3f}" fill="#3b250e"/>
      <polygon points="{s_left}" fill="#3b250e"/>
      <polygon points="{s_right}" fill="#3b250e"/>
      <text x="{gx - g.s(15.6):.3f}" y="{gy - g.s(6.2):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold">{esc_left}</text>
      <text x="{gx + g.s(15.6):.3f}" y="{gy + g.s(7.6):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold">{esc_right}</text>
      <text x="{gx:.3f}" y="{gy + g.s(8.9):.3f}" text-anchor="middle" fill="#3b250e" font-family="Georgia, serif" font-size="{glyph_lbl_sz:.3f}" font-weight="bold">{esc_planet}</text>
      {back_quote}
      {back_div}
      {back_summary}
      {back_footer}
    </g>
  </g>
  <text x="188" y="405" text-anchor="middle" fill="#9aa5ce" font-family="system-ui, sans-serif" font-size="11">Black Fill · Blue Score · Red Cut</text>

  <!-- PANEL 2: PAPER CUT VECTOR -->
  <rect x="376" y="76" width="328" height="340" rx="14" fill="#212333" stroke="#363b54" stroke-width="1.2"/>
  <text x="540" y="101" text-anchor="middle" fill="#f7768e" font-family="system-ui, sans-serif" font-size="11.5" font-weight="bold" letter-spacing="1.1">2. PAPER CUT VECTOR</text>
  <g transform="translate({ox2:.2f}, {oy2:.2f}) scale({sc:.4f})">
    <rect x="0" y="0" width="{g.box_w:.3f}" height="{g.box_h:.3f}" fill="#181a24" stroke="#565f89" stroke-width="0.45" stroke-dasharray="2.0,1.5"/>
    <g{rot_attr}>
      <path d="{cobalt_d_upright}" fill="#2a3491" fill-opacity="0.28" stroke="#f7768e" stroke-width="0.42" fill-rule="evenodd"/>
      <text x="{left_x:.3f}" y="{left_y + g.s(5.35):.3f}" text-anchor="middle" fill="#7aa2f7" font-family="Georgia, serif" font-size="{left_sz:.3f}" font-weight="bold">{esc_left}</text>
      <text x="{right_x:.3f}" y="{right_y + g.s(5.35):.3f}" text-anchor="middle" fill="#7aa2f7" font-family="Georgia, serif" font-size="{right_sz:.3f}" font-weight="bold">{esc_right}</text>
      <text x="{g.cx:.3f}" y="{g.cy + g.s(7.7):.3f}" text-anchor="middle" fill="#7aa2f7" font-family="Georgia, serif" font-size="{planet_sz:.3f}" font-weight="bold">{esc_planet}</text>
    </g>
  </g>
  <text x="540" y="405" text-anchor="middle" fill="#9aa5ce" font-family="system-ui, sans-serif" font-size="11">Single boolean-unioned path · zero overlaps</text>

  <!-- PANEL 3: UPRIGHT MOCKUP -->
  <rect x="728" y="76" width="328" height="340" rx="14" fill="#212333" stroke="#363b54" stroke-width="1.2"/>
  <text x="892" y="101" text-anchor="middle" fill="#e0af68" font-family="system-ui, sans-serif" font-size="11.5" font-weight="bold" letter-spacing="1.1">3. HANGING UPRIGHT</text>
  <g transform="translate({ox3:.2f}, {oy3:.2f}) scale({sc_up:.4f})">
    <path d="{outer_d}" fill="url(#goldBack)"/>
    <circle cx="{g.cx:.3f}" cy="{g.bail_cy_upright:.3f}" r="{g.r_hole:.3f}" fill="#212333"/>
    <path d="{cobalt_d_upright}" fill="url(#cobaltPaper)" fill-rule="evenodd"/>
    <text x="{left_x:.3f}" y="{left_y + g.s(5.35):.3f}" text-anchor="middle" fill="#f3d67a" font-family="Georgia, serif" font-size="{left_sz:.3f}" font-weight="bold">{esc_left}</text>
    <text x="{right_x:.3f}" y="{right_y + g.s(5.35):.3f}" text-anchor="middle" fill="#f3d67a" font-family="Georgia, serif" font-size="{right_sz:.3f}" font-weight="bold">{esc_right}</text>
    <text x="{g.cx:.3f}" y="{g.cy + g.s(7.7):.3f}" text-anchor="middle" fill="#f3d67a" font-family="Georgia, serif" font-size="{planet_sz:.3f}" font-weight="bold">{esc_planet}</text>
  </g>
  <text x="892" y="405" text-anchor="middle" fill="#9aa5ce" font-family="system-ui, sans-serif" font-size="11">Cobalt cardstock over gold backing</text>
</svg>
"""
    prev_svg = tmp_dir / "preview.svg"
    prev_png = out_dir / f"{prefix}_preview.png"
    prev_svg.write_text(svg, encoding="utf-8")
    run_inkscape([str(prev_svg), "--export-type=png", "--export-dpi=160", f"--export-filename={prev_png}"])
    return prev_png


def query_bbox_mm(svg_path: Path) -> tuple[float, float]:
    out = subprocess.check_output(["inkscape", str(svg_path), "--query-all"], stderr=subprocess.DEVNULL, text=True)
    first = out.splitlines()[0].split(",")
    return float(first[3]) / PX_PER_MM, float(first[4]) / PX_PER_MM


def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(
        description="Generate parametric LightBurn-ready Binary Orrery ornament SVGs (wood back + boolean-unioned paper front).",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter,
    )
    req = p.add_argument_group("required artwork strings & output")
    req.add_argument("--star-left", required=True, help="Initials/label for the upper-left binary star")
    req.add_argument("--star-right", required=True, help="Initials/label for the lower-right binary star")
    req.add_argument("--planet", required=True, help="Initials/label for the central ringed planet")
    req.add_argument("--line1", required=True, help="First line of the engraved back inscription")
    req.add_argument("--line2", default="", help="Optional second line of the engraved back inscription")
    req.add_argument("--out-dir", required=True, type=Path, help="Output directory for generated files")

    txt = p.add_argument_group("optional back text overrides")
    txt.add_argument(
        "--summary",
        default=None,
        help="Summary line below divider (defaults to '<star-left> · <planet> · <star-right>'; pass '' to omit)",
    )
    txt.add_argument("--footer", default="", help="Optional italic closing line at bottom of back engraving")

    geom = p.add_argument_group("geometry & stock nesting")
    geom.add_argument("--box-mm", type=float, default=75.0, help="Square stock box dimension in mm (ignored if --diameter-mm is set)")
    geom.add_argument("--diameter-mm", type=float, default=None, help="Explicit circle diameter in mm (overrides --box-mm)")
    geom.add_argument("--rotate-deg", type=float, default=45.0, help="Clockwise rotation in degrees for stock nesting (45 nests hook in corner; 0 for upright)")
    geom.add_argument("--margin-mm", type=float, default=0.75, help="Safety margin inside stock box in mm")
    geom.add_argument("--hole-mm", type=float, default=4.0, help="Hanging hole diameter in mm")
    geom.add_argument("--min-bridge-mm", type=float, default=1.75, help="Minimum paper bridge width in mm")

    out = p.add_argument_group("output options")
    out.add_argument("--prefix", default="binary_orrery", help="Filename prefix for generated artifacts")
    out.add_argument("--preview", action="store_true", help="Also render a 3-panel verification PNG")
    out.add_argument("--zip", dest="make_zip", action="store_true", help="Also bundle all 4 SVGs into a ZIP archive")
    return p.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    if shutil.which("inkscape") is None:
        print("error: 'inkscape' CLI is required on PATH for boolean unions and text-to-path.", file=sys.stderr)
        return 1

    g = compute_geometry(
        box_mm=args.box_mm,
        diameter_mm=args.diameter_mm,
        rotate_deg=args.rotate_deg,
        margin_mm=args.margin_mm,
        hole_mm=args.hole_mm,
        min_bridge_mm=args.min_bridge_mm,
    )

    summary = (
        f"{args.star_left} · {args.planet} · {args.star_right}"
        if args.summary is None
        else args.summary
    )

    args.out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="binary_orrery_") as tmp:
        tmp_dir = Path(tmp)
        wood_full, wood_cut, outer_d = build_wood_svgs(
            g=g,
            star_left=args.star_left,
            star_right=args.star_right,
            planet=args.planet,
            line1=args.line1,
            line2=args.line2,
            summary=summary,
            footer=args.footer,
            out_dir=args.out_dir,
            prefix=args.prefix,
            tmp_dir=tmp_dir,
        )
        paper_full, paper_cut, cobalt_d = build_paper_svgs(
            g=g,
            star_left=args.star_left,
            star_right=args.star_right,
            planet=args.planet,
            out_dir=args.out_dir,
            prefix=args.prefix,
            tmp_dir=tmp_dir,
        )

        generated = [wood_full, wood_cut, paper_full, paper_cut]
        if args.preview:
            generated.append(
                build_preview_png(
                    g=g,
                    outer_d=outer_d,
                    cobalt_d_upright=cobalt_d,
                    star_left=args.star_left,
                    star_right=args.star_right,
                    planet=args.planet,
                    line1=args.line1,
                    line2=args.line2,
                    summary=summary,
                    footer=args.footer,
                    out_dir=args.out_dir,
                    prefix=args.prefix,
                    tmp_dir=tmp_dir,
                )
            )

        if args.make_zip:
            zip_path = args.out_dir / f"{args.prefix}_laser_files.zip"
            with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                for p in (wood_full, wood_cut, paper_full, paper_cut):
                    zf.write(p, arcname=p.name)
            generated.append(zip_path)

    w_mm, h_mm = query_bbox_mm(wood_cut)
    pw_mm, ph_mm = query_bbox_mm(paper_cut)
    print(f"Circle diameter : {g.r_outer * 2:.2f} mm (canvas {g.box_w:.2f} x {g.box_h:.2f} mm, rot {g.rotate_deg:.1f}°)")
    print(f"Wood cut bbox   : {w_mm:.2f} x {h_mm:.2f} mm")
    print(f"Paper cut bbox  : {pw_mm:.2f} x {ph_mm:.2f} mm")
    for p in generated:
        print(f"  wrote {p}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
