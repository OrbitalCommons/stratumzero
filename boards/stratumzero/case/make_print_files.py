#!/usr/bin/env python3
"""Write print-ready 3MF/STL files for the calibrator case.

Run in the yapCAD plugin environment after exporting STLs:
  bin/yapcad tool --cwd REPO -- boards/stratumzero/case/make_print_files.py

Inputs: case/stl/*.stl (model frame). Outputs in case/export/:
- calibrator_case_front_shell.3mf: the shell, flipped face-down onto the bed.
- calibrator_case_ledblock.3mf: the LED block, underside on the bed (as modelled).
- calibrator_case_backplate.3mf: back plate, outside face down.
- matching print-oriented STLs, and calibrator_case_print_files.zip.
"""
import zipfile
from pathlib import Path
import numpy as np
import trimesh

D = Path(__file__).resolve().parent
OUT = D / 'export'; OUT.mkdir(exist_ok=True)


def load(name):
    m = trimesh.load(D / 'stl' / name); m.merge_vertices(); return m


def flip_face_down(meshes):
    """Rotate 180 deg about X (front face onto the bed) and drop to z=0, as a group."""
    R = trimesh.transformations.rotation_matrix(np.pi, [1, 0, 0])
    out = [m.copy() for m in meshes]
    for m in out: m.apply_transform(R)
    zmin = min(m.bounds[0][2] for m in out)
    lo = np.min([m.bounds[0] for m in out], axis=0); hi = np.max([m.bounds[1] for m in out], axis=0)
    shift = [-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -zmin]   # centre on the origin
    for m in out: m.apply_translation(shift)
    return out


def mesh_xml(m, oid, pid=None):
    v = '\n'.join(f'<vertex x="{x:.5f}" y="{y:.5f}" z="{z:.5f}"/>' for x, y, z in m.vertices)
    t = '\n'.join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in m.faces)
    p = f' pid="1" pindex="{pid}"' if pid is not None else ''
    return f'<object id="{oid}" type="model"{p}><mesh><vertices>\n{v}\n</vertices><triangles>\n{t}\n</triangles></mesh></object>'


def write_3mf(path, parts, name):
    """parts: [(mesh, part_name, colour_hex, material_name)] -> one object with components."""
    mats = ''.join(f'<base name="{mat}" displaycolor="{col}"/>' for _, _, col, mat in parts)
    objs = ''.join(mesh_xml(m, i + 1, i) for i, (m, _, _, _) in enumerate(parts))
    top = len(parts) + 1
    comps = ''.join(f'<component objectid="{i + 1}"/>' for i in range(len(parts)))
    model = ('<?xml version="1.0" encoding="UTF-8"?>\n'
             '<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
             f'<metadata name="Title">{name}</metadata><resources><basematerials id="1">{mats}</basematerials>'
             f'{objs}<object id="{top}" type="model"><components>{comps}</components></object></resources>'
             f'<build><item objectid="{top}"/></build></model>')
    ct = ('<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
          '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
          '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>')
    rels = ('<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('[Content_Types].xml', ct); z.writestr('_rels/.rels', rels); z.writestr('3D/3dmodel.model', model)


(shell,) = flip_face_down([load('calibrator_case_shell_dark.stl')])
# The LED block's underside is flat and already its lowest face: no flip.
block = load('calibrator_case_ledblock_dark.stl'); block.apply_translation([-block.bounds[:, 0].mean(), -block.bounds[:, 1].mean(), -block.bounds[0][2]])
# The plate's outside (countersunk) face is already its lowest face: no flip.
plate = load('calibrator_case_backplate_dark.stl'); plate.apply_translation([-plate.bounds[:, 0].mean(), -plate.bounds[:, 1].mean(), -plate.bounds[0][2]])

write_3mf(OUT / 'calibrator_case_front_shell.3mf',
          [(shell, 'shell', '#2B2E36FF', 'dark PETG')], 'StratumZero case - shell')
write_3mf(OUT / 'calibrator_case_ledblock.3mf', [(block, 'LED block', '#1A1A1FFF', 'dark PETG')], 'StratumZero case - LED block')
write_3mf(OUT / 'calibrator_case_backplate.3mf', [(plate, 'back plate', '#43464FFF', 'dark PETG')],
          'StratumZero case - back plate')
shell.export(OUT / 'calibrator_case_shell_dark_print.stl')
block.export(OUT / 'calibrator_case_ledblock_dark_print.stl')
plate.export(OUT / 'calibrator_case_backplate_dark_print.stl')
with zipfile.ZipFile(OUT / 'calibrator_case_print_files.zip', 'w', zipfile.ZIP_DEFLATED) as z:
    for f in ['calibrator_case_front_shell.3mf', 'calibrator_case_ledblock.3mf', 'calibrator_case_backplate.3mf',
              'calibrator_case_shell_dark_print.stl', 'calibrator_case_ledblock_dark_print.stl', 'calibrator_case_backplate_dark_print.stl']:
        z.write(OUT / f, f)
    z.write(D / 'README.md', 'README.md')
for f in sorted(OUT.iterdir()): print(f.name, f.stat().st_size)
