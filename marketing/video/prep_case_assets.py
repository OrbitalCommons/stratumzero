#!/usr/bin/env python3
"""Prepare 3D case GLBs and UV-laser-marked textures for the StratumZero launch video.

Reads:
  - boards/stratumzero/case/stl/calibrator_case_{shell,ledblock,backplate}_dark.stl
  - Laser artwork SVGs (checked-in placeholder templates in tools/laser/templates/
    by default, or a specific unit via --serial)

Writes to marketing/video/build/assets/:
  - case-shell.glb       (meshes: shell_body, shell_front with exact front-face UVs)
  - case-ledblock.glb    (mesh: ledblock)
  - case-backplate.glb   (meshes: backplate_body, backplate_rear with exact back-face UVs)
  - case-front-albedo.png, case-front-rough.png
  - case-back-albedo.png,  case-back-rough.png

All GLBs are exported directly in film.js world metres:
  wx = (kicad_x - 110.0) * 1e-3
  wy = (z_above_board_top + 1.6) * 1e-3
  wz = (kicad_y - 60.0) * 1e-3
where STL coordinates are (sx = kicad_x, sy = -kicad_y, sz = z_above_board_top).
"""
from __future__ import annotations

import argparse
import io
import pathlib
import re
import subprocess
import sys

import numpy as np
from PIL import Image
import resvg_py
import trimesh

MM = 0.001
# Exact outer-face bounds (mm, KiCad frame) matching boards/stratumzero/case & tools/laser/front_panel.py
FRONT_X0, FRONT_X1, FRONT_Y0, FRONT_Y1, FRONT_Z = 17.20, 204.31, 7.20, 118.40, 9.60
BACK_X0, BACK_X1, BACK_Y0, BACK_Y1, BACK_Z = 19.90, 201.61, 9.90, 110.10, -7.00


def stl_to_world(pts: np.ndarray) -> np.ndarray:
    """Transform STL mm (kicad_x, -kicad_y, z_above_top) -> Three.js world metres."""
    out = np.empty_like(pts, dtype=np.float64)
    out[:, 0] = (pts[:, 0] - 110.0) * MM
    out[:, 1] = (pts[:, 2] + 1.6) * MM
    out[:, 2] = (-pts[:, 1] - 60.0) * MM
    return out


def build_submesh(tris_stl: np.ndarray, uv_fn=None, smooth_deg: float = 35.0) -> trimesh.Trimesh:
    """Build a mesh from raw STL triangles with sharp crease-angle normals and optional UVs.

    Each triangle starts unshared, then vertices sharing both position (within 1e-4 mm)
    and compatible face normal (within smooth_deg) are merged. That keeps curved LED bores
    and rounded corners smooth while keeping honeycomb walls and 90-degree edges razor sharp.
    """
    n_tri = len(tris_stl)
    tris_w = stl_to_world(tris_stl.reshape(-1, 3)).reshape(n_tri, 3, 3)

    # Compute per-face unit normals
    e1 = tris_w[:, 1] - tris_w[:, 0]
    e2 = tris_w[:, 2] - tris_w[:, 0]
    fn = np.cross(e1, e2)
    fl = np.linalg.norm(fn, axis=1, keepdims=True)
    fn = np.divide(fn, np.maximum(fl, 1e-12))

    # Flat/unmerged vertex arrays first (3 * n_tri vertices)
    verts = tris_w.reshape(-1, 3).astype(np.float32)
    face_idx = np.arange(3 * n_tri, dtype=np.int64).reshape(n_tri, 3)
    v_fn = np.repeat(fn, 3, axis=0)

    # Smooth normals within crease threshold using quantized spatial buckets
    cos_thresh = np.cos(np.deg2rad(smooth_deg))
    q = np.round(tris_stl.reshape(-1, 3) * 100.0).astype(np.int64)  # 0.01 mm grid
    # Group vertex indices by quantized position
    order = np.lexsort((q[:, 2], q[:, 1], q[:, 0]))
    q_sorted = q[order]
    diffs = np.any(q_sorted[1:] != q_sorted[:-1], axis=1)
    splits = np.concatenate(([0], np.flatnonzero(diffs) + 1, [len(order)]))

    normals = v_fn.copy()
    for s0, s1 in zip(splits[:-1], splits[1:]):
        if s1 - s0 <= 1:
            continue
        idxs = order[s0:s1]
        g_fn = v_fn[idxs]
        # Pairwise cosine similarity among faces meeting at this vertex
        dots = g_fn @ g_fn.T
        # Average normals of all faces within crease angle of each corner's own face
        weights = (dots >= cos_thresh).astype(np.float64)
        avg = weights @ g_fn
        al = np.linalg.norm(avg, axis=1, keepdims=True)
        normals[idxs] = np.divide(avg, np.maximum(al, 1e-12))

    uv = None
    if uv_fn is not None:
        uv = uv_fn(tris_stl.reshape(-1, 3)).astype(np.float32)

    mesh = trimesh.Trimesh(
        vertices=verts,
        faces=face_idx,
        vertex_normals=normals.astype(np.float32),
        process=False,
    )
    if uv is not None:
        # Note: trimesh expects OpenGL bottom-left UV (v=0 bottom) and flips v->1-v on GLB export,
        # which yields glTF top-left UV (v=0 top) matching PNG top-left images with flipY=false.
        mesh.visual = trimesh.visual.TextureVisuals(uv=uv)
    return mesh


def export_shell(stl_path: pathlib.Path, out_path: pathlib.Path) -> None:
    src = trimesh.load(stl_path, force="mesh")
    tri_z = src.triangles[:, :, 2]
    nz = src.face_normals[:, 2]
    is_front = (np.abs(tri_z - FRONT_Z).max(axis=1) < 0.05) & (nz > 0.99)

    def front_uv(pts_stl: np.ndarray) -> np.ndarray:
        u = (pts_stl[:, 0] - FRONT_X0) / (FRONT_X1 - FRONT_X0)
        # kicad_y = -sy; SVG top is FRONT_Y0, bottom is FRONT_Y1.
        # Provide OpenGL bottom-left v (1 at top, 0 at bottom) because trimesh flips v on GLB export.
        v_top = (-pts_stl[:, 1] - FRONT_Y0) / (FRONT_Y1 - FRONT_Y0)
        return np.column_stack([u, 1.0 - v_top])

    m_body = build_submesh(src.triangles[~is_front], uv_fn=None)
    m_front = build_submesh(src.triangles[is_front], uv_fn=front_uv)

    scene = trimesh.Scene()
    scene.add_geometry(m_body, node_name="shell_body", geom_name="shell_body")
    scene.add_geometry(m_front, node_name="shell_front", geom_name="shell_front")
    scene.export(out_path)
    print(f"wrote {out_path.name}: body={len(m_body.faces)} tris, front={len(m_front.faces)} tris")


def export_ledblock(stl_path: pathlib.Path, out_path: pathlib.Path) -> None:
    src = trimesh.load(stl_path, force="mesh")
    m = build_submesh(src.triangles, uv_fn=None)
    scene = trimesh.Scene()
    scene.add_geometry(m, node_name="ledblock", geom_name="ledblock")
    scene.export(out_path)
    print(f"wrote {out_path.name}: {len(m.faces)} tris")


def export_backplate(stl_path: pathlib.Path, out_path: pathlib.Path) -> None:
    src = trimesh.load(stl_path, force="mesh")
    tri_z = src.triangles[:, :, 2]
    nz = src.face_normals[:, 2]
    is_rear = (np.abs(tri_z - BACK_Z).max(axis=1) < 0.05) & (nz < -0.99)

    def rear_uv(pts_stl: np.ndarray) -> np.ndarray:
        # Seen from behind: SVG x = BACK_X1 - kicad_x (connectors on left edge)
        u = (BACK_X1 - pts_stl[:, 0]) / (BACK_X1 - BACK_X0)
        v_top = (-pts_stl[:, 1] - BACK_Y0) / (BACK_Y1 - BACK_Y0)
        return np.column_stack([u, 1.0 - v_top])

    m_body = build_submesh(src.triangles[~is_rear], uv_fn=None)
    m_rear = build_submesh(src.triangles[is_rear], uv_fn=rear_uv)

    scene = trimesh.Scene()
    scene.add_geometry(m_body, node_name="backplate_body", geom_name="backplate_body")
    scene.add_geometry(m_rear, node_name="backplate_rear", geom_name="backplate_rear")
    scene.export(out_path)
    print(f"wrote {out_path.name}: body={len(m_body.faces)} tris, rear={len(m_rear.faces)} tris")


def svg_to_laser_textures(
    svg_path: pathlib.Path,
    out_albedo: pathlib.Path,
    out_rough: pathlib.Path,
    width_px: int,
    base_rgb: tuple[int, int, int],
    mark_rgb: tuple[int, int, int],
    base_rough: float = 0.48,
    mark_rough: float = 0.90,
) -> None:
    """Rasterize the engrave + pattern layers of a laser SVG into albedo & roughness PNGs."""
    import xml.etree.ElementTree as ET

    ET.register_namespace("", "http://www.w3.org/2000/svg")
    root = ET.fromstring(svg_path.read_text(encoding="utf-8"))
    # Strip reference groups (red alignment hairlines)
    for parent in root.iter():
        for child in list(parent):
            cid = child.attrib.get("id", "")
            layer = child.attrib.get("data-layer", "")
            if cid == "reference" or cid.startswith("ref-") or layer == "reference":
                parent.remove(child)
    # Paint all remaining visible shapes pure white so alpha gives a crisp anti-aliased mask
    for elem in root.iter():
        fill = elem.attrib.get("fill")
        if fill and fill.lower() != "none":
            elem.attrib["fill"] = "#ffffff"
        stroke = elem.attrib.get("stroke")
        if stroke and stroke.lower() != "none":
            elem.attrib["stroke"] = "#ffffff"

    # Set explicit pixel width/height matching viewBox aspect ratio for resvg
    vb = [float(x) for x in root.attrib["viewBox"].replace(",", " ").split()]
    vw, vh = vb[2], vb[3]
    height_px = max(1, int(round(width_px * vh / vw)))
    root.attrib["width"] = str(width_px)
    root.attrib["height"] = str(height_px)

    svg = ET.tostring(root, encoding="unicode")
    png_bytes = resvg_py.svg_to_bytes(svg_string=svg)
    mask_img = Image.open(io.BytesIO(png_bytes)).convert("RGBA")
    arr = np.asarray(mask_img, dtype=np.float32)
    m = arr[:, :, 3] / 255.0  # 0 = bare case, 1 = laser-marked

    base = np.array(base_rgb, dtype=np.float32)
    mark = np.array(mark_rgb, dtype=np.float32)
    albedo = np.clip(base[None, None, :] * (1.0 - m[:, :, None]) + mark[None, None, :] * m[:, :, None], 0, 255).astype(np.uint8)
    Image.fromarray(albedo, mode="RGB").save(out_albedo, optimize=True)

    rough_val = np.clip((base_rough * (1.0 - m) + mark_rough * m) * 255.0, 0, 255).astype(np.uint8)
    Image.fromarray(rough_val, mode="L").save(out_rough, optimize=True)
    print(f"wrote {out_albedo.name} ({mask_img.width}x{mask_img.height}, mark coverage {m.mean()*100:.1f}%)")


def ensure_laser_svgs(repo_root: pathlib.Path, serial: str | None, out_dir: pathlib.Path) -> tuple[pathlib.Path, pathlib.Path]:
    """Find or generate the front and back laser SVGs (checked-in placeholder templates by default)."""
    if not serial:
        tpl_dir = repo_root / "tools/laser/templates"
        front = tpl_dir / "stratumzero-front-template.svg"
        back = tpl_dir / "stratumzero-back-template.svg"
        if front.exists() and back.exists():
            return front, back
        laser_dir = out_dir / "laser"
        laser_dir.mkdir(parents=True, exist_ok=True)
        cmd = [
            "uv", "run", "-q", "--python", "3.12",
            "--with", "moms-apriltag", "--with", "matplotlib", "--with", "numpy", "--with", "shapely", "--with", "segno",
            "python", str(repo_root / "tools/laser/front_panel.py"), "--template", "--out", str(laser_dir),
        ]
        print("generating placeholder template laser SVGs")
        subprocess.run(cmd, check=True)
        return laser_dir / "stratumzero-front-template.svg", laser_dir / "stratumzero-back-template.svg"

    for candidate_dir in (repo_root / "tools/laser/out", out_dir / "laser"):
        front = candidate_dir / f"{serial}-front-panel.svg"
        back = candidate_dir / f"{serial}-back-plate.svg"
        if front.exists() and back.exists():
            return front, back

    laser_dir = out_dir / "laser"
    laser_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        "uv", "run", "-q", "--python", "3.12",
        "--with", "moms-apriltag", "--with", "matplotlib", "--with", "numpy", "--with", "shapely", "--with", "segno",
        "python", str(repo_root / "tools/laser/front_panel.py"), serial, "--out", str(laser_dir),
    ]
    print("generating laser SVGs for", serial)
    subprocess.run(cmd, check=True)
    return laser_dir / f"{serial}-front-panel.svg", laser_dir / f"{serial}-back-plate.svg"


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--serial", default=None, help="specific unit serial for laser artwork (default: placeholder templates)")
    ap.add_argument("--out", default=None, help="output assets dir (default marketing/video/build/assets)")
    args = ap.parse_args()

    here = pathlib.Path(__file__).resolve().parent
    repo_root = here.parents[1]
    out_dir = pathlib.Path(args.out) if args.out else here / "build/assets"
    out_dir.mkdir(parents=True, exist_ok=True)

    stl_dir = repo_root / "boards/stratumzero/case/stl"
    export_shell(stl_dir / "calibrator_case_shell_dark.stl", out_dir / "case-shell.glb")
    export_ledblock(stl_dir / "calibrator_case_ledblock_dark.stl", out_dir / "case-ledblock.glb")
    export_backplate(stl_dir / "calibrator_case_backplate_dark.stl", out_dir / "case-backplate.glb")

    front_svg, back_svg = ensure_laser_svgs(repo_root, args.serial, out_dir)
    # Dark satin charcoal case with crisp UV-laser frosted marks:
    # Subtle satin silver-gray stars on the front so the 64 glowing optical LEDs lead the eye;
    # crisp high-contrast markings on the back data plate, connector icons, logo and QR code.
    svg_to_laser_textures(
        front_svg,
        out_dir / "case-front-albedo.png",
        out_dir / "case-front-rough.png",
        width_px=2400,
        base_rgb=(20, 23, 30),
        mark_rgb=(116, 126, 144),
        base_rough=0.46,
        mark_rough=0.88,
    )
    svg_to_laser_textures(
        back_svg,
        out_dir / "case-back-albedo.png",
        out_dir / "case-back-rough.png",
        width_px=2400,
        base_rgb=(22, 25, 32),
        mark_rgb=(228, 234, 245),
        base_rough=0.46,
        mark_rough=0.90,
    )


if __name__ == "__main__":
    main()
