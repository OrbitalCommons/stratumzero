module calibrator_case

# Two-colour 3D-printed case for the GPS time calibrator carrier
# (boards/gps-time-calibrator, 180 x 100 mm, 1.6 mm two-layer).
#
# Frame: board coordinates with Y flipped (X = KiCad x, Y = -KiCad y), so the
# top view matches KiCad. Z = 0 is the board top surface; the board occupies
# Z -1.6..0. The board outline is X 20..200, Y -110..-10.
#
# Parts (all in this one frame, so the STLs line up in the slicer):
#   SHELL   dark body: flat top (print face-down), walls, round LED light
#           tubes, corner bosses for M3 heat-set inserts, round SMA holes,
#           USB-C opening, side window for the PPS LED (D74)
#   WINDOWS clear inserts: thin discs over the 64 display LEDs and a disc in
#           the right wall between J7 and J5 for the edge-facing PPS LED;
#           print with SHELL as a second material
#   PLATE   dark back plate: countersunk M3 holes, standoffs, vent slots
#   PREVIEW shell + windows + plate + a board/connector envelope, exploded,
#           as a list so each part keeps its material colour
#
# Assembly: hold the board component-side down at a few degrees, left end
# raised; push the three SMA barrels out through the round holes in the right
# wall, then swing the left end down so the board presses flush onto the four
# corner bosses. Fit the back plate and drive 4x M3x12 countersunk screws
# (ISO 10642) through plate, standoffs and board into M3x5.7 heat-set inserts.
#
# Geometry sources: board outline/holes/LEDs from calibrator.kicad_pcb,
# part heights from fab/calibrator.step, SMA profile from
# 3dmodels/SMA_Amphenol_132289_EdgeMount.step (flange back at x 201.66,
# barrel envelope 6.36 mm dia centred ~0.50 mm above the board top).

# Axis-aligned box from extents.
command bx(x0: float, y0: float, z0: float, x1: float, y1: float, z1: float) -> solid:
    emit translate(box(x1 - x0, y1 - y0, z1 - z0), (x0 + x1) / 2.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0)

# Vertical cylinder at (x, y) from z0 to z1.
command vcyl(x: float, y: float, r: float, z0: float, z1: float) -> solid:
    emit translate(cylinder(r, z1 - z0), x, y, z0)

# Cylinder along +X at (y, z) from x0 to x1.
command xcyl(y: float, z: float, r: float, x0: float, x1: float) -> solid:
    emit translate(rotate(cylinder(r, x1 - x0), 0.0, 90.0, 0.0), x0, y, z)

# Cylinder along +Y at (x, z) from y0 to y1.
command ycyl(x: float, z: float, r: float, y0: float, y1: float) -> solid:
    emit translate(rotate(cylinder(r, y1 - y0), -90.0, 0.0, 0.0), x, y0, z)

# Box with rounded vertical edges: one extruded rounded-rectangle outline
# (unioning boxes and corner cylinders that share top/bottom faces leaves a
# seam on the manifold engine). Corners CCW from bottom-right, 9 points each.
command rr_cx(k: int, x0: float, x1: float, r: float) -> float:
    let v: float = x1 - r
    if k >= 2:
        v = x0 + r
    emit v

command rr_cy(k: int, y0: float, y1: float, r: float) -> float:
    let v: float = y0 + r
    if k == 1 or k == 2:
        v = y1 - r
    emit v

command rbox(x0: float, y0: float, z0: float, x1: float, y1: float, z1: float, r: float) -> solid:
    let pts: list<point> = [point(rr_cx(k, x0, x1, r) + r * cos(radians(-90.0 + 90.0 * k + 11.25 * i)),
                                  rr_cy(k, y0, y1, r) + r * sin(radians(-90.0 + 90.0 * k + 11.25 * i)))
                            for k in range(4) for i in range(9)]
    emit translate(extrude(polygon(pts), z1 - z0), 0.0, 0.0, z0)

command led_x(i: int) -> float:
    emit 32.0 + 6.0 * i

command led_y(j: int) -> float:
    emit 0.0 - (48.0 + 12.0 * j)

# Corner mounting holes H2..H5 (KiCad 24/196, 14/106).
command hole_x(k: int) -> float:
    let v: float = 196.0
    if k == 0 or k == 2:
        v = 24.0
    emit v

command hole_y(k: int) -> float:
    let v: float = -106.0
    if k < 2:
        v = -14.0
    emit v

# PPS side window (D74 at the board edge between J7 and J5).
command pps_y() -> float:
    emit -79.975

command pps_z() -> float:
    emit 0.8

command pps_r() -> float:
    emit 1.75

# SMA J6 (trigger in), J7 (trigger out), J5 (GPS) centre Y.
command sma_y(k: int) -> float:
    emit 0.0 - (50.0 + 20.0 * k)

# One hex prism cutting into a wall from outside. k: 0 top (+Y face),
# 1 base (-Y face), 2 left (-X face), 3 right (+X face). Hexes are pointy
# along the wall's long direction.
command hex_prism(k: int, a: float, z: float, face: float, r: float, depth: float) -> solid:
    let p: solid = extrude(regular_polygon(6, r), depth)
    let out: solid = translate(rotate(p, 90.0, 0.0, 0.0), a, face + 0.5, z)
    if k == 1:
        out = translate(rotate(p, -90.0, 0.0, 0.0), a, face - 0.5, z)
    if k == 2:
        out = translate(rotate(rotate(p, 0.0, 0.0, 90.0), 0.0, 90.0, 0.0), face - 0.5, a, z)
    if k == 3:
        out = translate(rotate(rotate(p, 0.0, 0.0, 90.0), 0.0, -90.0, 0.0), face + 0.5, a, z)
    emit out

# Cells to leave solid on a wall (connectors, PPS window, tripod insert).
# Returns 1.0 to keep the cell solid (a bool return used in an `if` crashes the
# 1.1.0 runtime: "EmitResult has no attribute is_truthy").
command hex_keep(k: int, a: float, z: float, r: float, tx: float, tz: float, tr: float) -> float:
    let keep: bool = false
    if k == 1:
        keep = sqrt((a - tx) * (a - tx) + (z - tz) * (z - tz)) < tr + 2.0 + r
    if k == 3:
        let usb: bool = a > -36.6 - 1.0 - r and a < -23.4 + 1.0 + r
        let sma: bool = abs(a + 50.0) < 5.1 + r or abs(a + 70.0) < 5.1 + r or abs(a + 90.0) < 5.1 + r
        let pps: bool = abs(a - pps_y()) < pps_r() + 1.2 + r
        keep = usb or sma or pps
    let v: float = 0.0
    if keep:
        v = 1.0
    emit v

# Union of every hex prism for one wall: a single cutting tool, so the shell
# takes one boolean per wall instead of one per cell. Seeded with a box far
# outside the part (unions of small disjoint prisms are cheap).
command hex_field(k: int, a0: float, a1: float, face: float, zb: float, zt: float,
                  z_thru0: float, z_thru1: float, r: float, web: float,
                  blind: float, thru: float, tx: float, tz: float, tr: float) -> solid:
    let cr: float = r + web / 1.7320508
    let sa: float = 1.5 * cr
    let sz: float = 1.7320508 * cr
    let hz: float = 0.8660254 * r
    let ncol: int = floor((a1 - a0 - 2.0 * r) / sa) + 1
    let c0: float = (a0 + a1) / 2.0 - sa * (ncol - 1) / 2.0
    let field: solid = bx(1000.0, 1000.0, 1000.0, 1001.0, 1001.0, 1001.0)
    for i in range(ncol):
        let va: float = c0 + sa * i
        for j in range(8):
            let vz: float = zb + 1.2 + hz + sz * j + 0.5 * sz * (i % 2)
            let kept: float = hex_keep(k, va, vz, r, tx, tz, tr)
            if vz + hz <= zt - 1.2 and kept < 0.5:
                let deep: float = blind + 0.5
                if vz - hz >= z_thru0 and vz + hz <= z_thru1:
                    deep = thru
                field = union(field, hex_prism(k, va, vz, face, r, deep))
    emit field

@meta(material={"name": "dark PETG", "color": [0.17, 0.18, 0.21]})
command SHELL(
    clr: float @ui(label="Board-to-wall clearance", min=0.2, max=1.0, group="Fit") = 0.4,
    wall: float @ui(label="Wall", min=1.6, max=4.0, group="Body") = 2.4,
    top: float @ui(label="Top skin", min=1.2, max=3.0, group="Body") = 2.0,
    h_in: float @ui(label="Board top to skin underside", min=7.0, max=12.0, group="Body") = 7.6,
    gap_below: float @ui(label="Board bottom to plate", min=2.2, max=6.0, group="Body") = 2.4,
    plate_t: float @ui(label="Back plate thickness", min=2.4, max=5.0, group="Body") = 3.0,
    corner_r: float @ui(label="Corner radius", min=0.5, max=6.0, group="Body") = 3.0,
    win: float @ui(label="LED window", min=2.0, max=5.0, group="Windows") = 4.0,
    tube_wall: float @ui(label="Light tube wall", min=0.6, max=1.2, group="Windows") = 0.8,
    tube_gap: float @ui(label="Tube bottom above board", min=1.4, max=3.0, group="Windows") = 1.6,
    tapped: bool @ui(label="Tapped M3 holes (else heat-set inserts)", group="Fasteners") = true,
    tap_d: float @ui(label="Tap pilot hole (M3 tap drill 2.5 + print shrink)", min=2.3, max=2.9, group="Fasteners") = 2.6,
    tap_depth: float @ui(label="Tapped hole depth", min=5.0, max=7.5, group="Fasteners") = 7.0,
    insert_d: float @ui(label="Heat-set insert hole", min=2.5, max=5.0, group="Fasteners") = 4.0,
    insert_depth: float @ui(label="Insert hole depth", min=3.0, max=7.0, group="Fasteners") = 6.5,
    oled_open: bool @ui(label="Open OLED aperture (else clear window)", group="Windows") = true,
    labels: bool @ui(label="Engraved labels (non-manifold)", group="Body") = false,
    vents: bool @ui(label="Honeycomb around the edge walls", group="Vents") = true,
    vent_r: float @ui(label="Hex circumradius", min=1.0, max=3.0, group="Vents") = 1.75,
    vent_web: float @ui(label="Web between hexes", min=0.8, max=2.0, group="Vents") = 1.0,
    vent_blind: float @ui(label="Blind hex depth", min=0.4, max=2.0, group="Vents") = 1.0,
    base: float @ui(label="Bottom wall (base) thickness", min=2.4, max=12.0, group="Tripod") = 8.0,
    tripod: bool @ui(label="1/4-20 tripod insert in the base", group="Tripod") = true,
    tripod_hole: float @ui(label="Insert hole diameter", min=6.0, max=10.5, group="Tripod") = 8.0,
    tripod_depth: float @ui(label="Insert hole depth", min=4.0, max=10.0, group="Tripod") = 6.5
) -> solid:
    require h_in > 6.9
    require h_in + top > 9.2
    require win + 0.4 + tube_wall <= 6.0
    require tripod_depth + 0.8 <= base
    let tb: float = 1.6
    let zt: float = h_in + top
    let zb: float = 0.0 - tb - gap_below - plate_t
    # Interior: board outline + clearance; right side reaches the SMA flange backs.
    let ix0: float = 20.0 - clr
    let ix1: float = 201.66 + 0.25
    let iy0: float = -110.0 - clr
    let iy1: float = -10.0 + clr
    # Orientation in use: the window face (+Z) is the front, toward the camera;
    # the board's top edge (Y max) is up, so the honeycomb vents are in that
    # wall; the connectors are on the right; the thick base (Y min) carries the
    # tripod insert.
    let outer: solid = rbox(ix0 - wall, iy0 - base, zb, ix1 + wall, iy1 + wall, zt, corner_r)
    let cavity: solid = bx(ix0, iy0, zb - 1.0, ix1, iy1, h_in)
    let body: solid = difference(outer, cavity)

    # Corner bosses down to the board top: M3 pilot holes to tap (default) or
    # heat-set insert holes.
    let hole_r: float = insert_d / 2.0
    let hole_d: float = insert_depth
    if tapped:
        hole_r = tap_d / 2.0
        hole_d = tap_depth
    require hole_d < h_in + 0.5
    for k in range(4):
        let hx: float = hole_x(k)
        let hy: float = hole_y(k)
        body = difference(union(body, vcyl(hx, hy, 3.5, 0.0, h_in + 0.5)), vcyl(hx, hy, hole_r, -1.0, hole_d))

    # Round light tubes over the 64 display LEDs: one solid bar per row with a
    # bore per LED (6 mm pitch leaves at least a tube_wall web between bores).
    let bore: float = win / 2.0 + 0.2
    let half: float = bore + tube_wall
    for j in range(4):
        let ly: float = led_y(j)
        let row: solid = bx(led_x(0) - 3.0, ly - half, tube_gap, led_x(15) + 3.0, ly + half, h_in + 0.5)
        body = union(body, row)
        for i in range(16):
            let lx: float = led_x(i)
            body = difference(body, vcyl(lx, ly, bore, tube_gap - 1.0, h_in + 0.1),
                              vcyl(lx, ly, win / 2.0, h_in, zt + 1.0))

    # PPS LED D74 (198.7, -79.975) sits at the board edge between J7 and J5 and
    # is viewed from the side: a round window through the right wall.
    let ind: solid = difference(body, xcyl(pps_y(), pps_z(), pps_r(), ix1 - 1.0, ix1 + wall + 1.0))

    # OLED (DS1) glass: X 136.1..157.9, Y -89.8..-79.0, 5.8 mm above the board.
    let oled_top: float = zt - 0.6
    let cut: solid = difference(ind, bx(135.5, -90.4, h_in - 1.0, 158.5, -78.4, oled_top),
                                bx(141.0, -76.9, h_in - 1.0, 153.0, -73.9, 9.0))
    let opened: solid = cut
    if oled_open:
        opened = difference(cut, bx(135.5, -90.4, h_in - 1.0, 158.5, -78.4, zt + 1.0))

    # Round SMA holes in the right wall (barrel envelope 6.36 mm).
    let sma_z: float = 0.5
    let sma_r: float = 3.6
    let slotted: solid = opened
    for k in range(3):
        let sy: float = sma_y(k)
        # Relief behind the flange's lower half: it swings ~0.3 mm into the wall
        # while the board is tilted to push the barrels through.
        slotted = difference(slotted, xcyl(sy, sma_z, sma_r, ix1 - 1.0, ix1 + wall + 1.0),
                             bx(ix1 - 1.0, sy - 5.1, zb - 1.0, ix1 + 0.6, sy + 5.1, -0.5))

    # USB-C J3 (receptacle centre Y -30, shell ~8.9 x 3.3, centre ~1.6 above board).
    let usb: solid = difference(slotted, bx(ix1 - 1.0, -34.8, -0.4, ix1 + wall + 1.0, -25.2, 3.6),
                                bx(ix1 + 0.8, -36.6, -1.9, ix1 + wall + 1.0, -23.4, 5.1))

    # Tripod insert position: centre of the base.
    let tx: float = (ix0 - wall + ix1 + wall) / 2.0
    let tz: float = (zb + zt) / 2.0
    let yb: float = iy0 - base

    # Close-packed honeycomb all the way around the edge walls. Hexes between
    # the back plate and the front skin go through for airflow; the rest are
    # blind so each wall reads as one pattern. Connectors, the PPS window and
    # the tripod insert keep solid surrounds.
    let vented: solid = usb
    if vents:
        let zt0: float = 0.0 - tb - gap_below + 0.2
        let zt1: float = h_in - 0.3
        let xa: float = ix0 - wall + corner_r + 1.0
        let xb: float = ix1 + wall - corner_r - 1.0
        let ya: float = yb + corner_r + 1.0
        let yc: float = iy1 + wall - corner_r - 1.0
        let f_top: solid = hex_field(0, xa, xb, iy1 + wall, zb, zt, zt0, zt1, vent_r, vent_web, vent_blind, wall + 1.0, tx, tz, tripod_hole / 2.0)
        let f_base: solid = hex_field(1, xa, xb, yb, zb, zt, zt0, zt1, vent_r, vent_web, vent_blind, base + 1.0, tx, tz, tripod_hole / 2.0)
        let f_left: solid = hex_field(2, ya, yc, ix0 - wall, zb, zt, zt0, zt1, vent_r, vent_web, vent_blind, wall + 1.0, tx, tz, tripod_hole / 2.0)
        let f_right: solid = hex_field(3, ya, yc, ix1 + wall, zb, zt, zt0, zt1, vent_r, vent_web, vent_blind, wall + 1.0, tx, tz, tripod_hole / 2.0)
        vented = difference(usb, f_top, f_base, f_left, f_right)

    # 1/4-20 heat-set insert in the centre of the base, pressed in from below;
    # blind, entirely inside the base wall.
    let based: solid = vented
    if tripod:
        based = difference(vented, ycyl(tx, tz, tripod_hole / 2.0, yb - 1.0, yb + tripod_depth),
                           translate(rotate(cone(tripod_hole / 2.0 + 0.6, tripod_hole / 2.0 - 0.01, 0.6), -90.0, 0.0, 0.0), tx, yb - 0.01, tz))

    # Connector and indicator labels engraved into the top face.
    let out: solid = based
    if labels:
        # engrave_text leaves ~45 non-manifold edges (glyph overlaps), and
        # text_solid is unusable in yapCAD 1.1.0 (checker allows 3 args,
        # runtime needs 4), so labels default off; most slicers repair it.
        let up: vector3d = vector(0.0, 0.0, 1.0)
        let e1: solid = engrave_text(based, "USB", vector(192.0, -31.0, zt), up, 3.0, 0.4, 0.3)
        let e2: solid = engrave_text(e1, "IN", vector(192.0, -51.0, zt), up, 3.0, 0.4, 0.3)
        let e3: solid = engrave_text(e2, "OUT", vector(192.0, -71.0, zt), up, 3.0, 0.4, 0.3)
        let e4: solid = engrave_text(e3, "GPS", vector(192.0, -91.0, zt), up, 3.0, 0.4, 0.3)
        out = engrave_text(e4, "PPS", vector(195.0, -81.0, zt), up, 2.5, 0.4, 0.3)
    emit out

@meta(material={"name": "clear PETG", "color": [0.45, 0.85, 1.0]})
command WINDOWS(
    h_in: float = 7.6,
    top: float = 2.0,
    win: float = 4.0,
    win_t: float @ui(label="Clear window thickness", min=0.4, max=2.0, group="Windows") = 0.6,
    oled_open: bool = true,
    wall: float = 2.4
) -> solid:
    require win_t <= top
    require win_t <= wall
    let zt: float = h_in + top
    # PPS side window: flush with the outside of the right wall.
    let wx1: float = 201.66 + 0.25 + wall
    let w: solid = xcyl(pps_y(), pps_z(), pps_r(), wx1 - win_t, wx1)
    for j in range(4):
        for i in range(16):
            w = union(w, vcyl(led_x(i), led_y(j), win / 2.0, zt - win_t, zt))
    if not oled_open:
        w = union(w, bx(135.5, -90.4, zt - win_t, 158.5, -78.4, zt))
    emit w

@meta(material={"name": "dark PETG", "color": [0.26, 0.27, 0.31]})
command PLATE(
    clr: float = 0.4,
    wall: float = 2.4,
    gap_below: float = 2.4,
    plate_t: float = 3.0,
    plate_clr: float @ui(label="Plate-to-wall clearance", min=0.1, max=0.6, group="Fit") = 0.3,
    head_d: float @ui(label="Countersink diameter", min=5.5, max=8.0, group="Fasteners") = 6.9,
    vents: bool @ui(label="Vent slots (off: the edge honeycomb vents the case)", group="Body") = false,
    h1_pocket: float @ui(label="H1 nut pocket depth", min=0.0, max=2.4, group="Fasteners") = 1.6
) -> solid:
    require h1_pocket <= plate_t - 1.0
    let tb: float = 1.6
    let ztop: float = 0.0 - tb - gap_below
    let zb: float = ztop - plate_t
    let ix0: float = 20.0 - clr
    let ix1: float = 201.66 + 0.25
    let iy0: float = -110.0 - clr
    let iy1: float = -10.0 + clr
    # H1 module clamp: M3x8 ISO 7380 through module 1.0 + spacer 2.0 + carrier
    # 1.6 leaves 3.4 mm below the board for an ISO 4032 nut (2.4) and the tail.
    # A blind pocket in the plate's inner face gives 2.4 + 1.6 = 4.0 mm of room.
    let p: solid = difference(rbox(ix0 + plate_clr, iy0 + plate_clr, zb, ix1 - plate_clr, iy1 - plate_clr, ztop, 1.0),
                              vcyl(155.0, -36.8, 4.1, ztop - h1_pocket, ztop + 0.7))
    for k in range(4):
        let hx: float = hole_x(k)
        let hy: float = hole_y(k)
        # Standoff, clearance hole and a 90 degree countersink for ISO 10642 M3 heads.
        p = difference(union(p, vcyl(hx, hy, 3.5, ztop - 0.5, 0.0 - tb)), vcyl(hx, hy, 1.7, zb - 1.0, 0.0),
                       translate(cone(head_d / 2.0 + 0.05, 1.5, head_d / 2.0 + 0.05 - 1.5), hx, hy, zb - 0.05))
    if vents:
        for i in range(10):
            let vx: float = 134.0 + 4.0 * i
            p = difference(p, bx(vx - 0.9, -73.0, zb - 1.0, vx + 0.9, -57.0, ztop + 1.0))
    emit p

# Board slab and connector envelopes for the preview.
@meta(material={"name": "FR4 + parts", "color": [0.12, 0.45, 0.22]})
command board_envelope() -> solid:
    let b: solid = bx(20.0, -110.0, -1.6, 200.0, -10.0, 0.0)
    for k in range(3):
        let sy: float = sma_y(k)
        b = union(b, bx(195.25, sy - 4.76, -3.58, 201.66, sy + 4.76, 4.34), xcyl(sy, 0.5, 3.18, 201.6, 212.7))
    let usbc: solid = bx(192.9, -34.5, -0.05, 201.45, -25.5, 3.21)
    let module_env: solid = bx(145.0, -55.0, 0.0, 165.0, -10.0, 4.6)
    let oled: solid = bx(133.3, -101.9, 0.0, 160.7, -74.1, 5.8)
    let ocxo: solid = bx(152.6, -67.8, 0.0, 163.4, -59.2, 4.0)
    emit union(b, usbc, module_env, oled, ocxo)

# The board envelope on its own (for coloured renders and fit checks).
@meta(material={"name": "FR4 + parts", "color": [0.12, 0.45, 0.22]})
command BOARD() -> solid:
    emit board_envelope()

command PREVIEW(explode: float @ui(widget="slider", label="Explode", min=0.0, max=40.0, step=1.0) = 20.0) -> list<solid>:
    # A list keeps each part's @meta material colour in the viewer.
    emit [translate(SHELL(), 0.0, 0.0, explode), translate(WINDOWS(), 0.0, 0.0, explode),
          translate(PLATE(), 0.0, 0.0, 0.0 - explode), BOARD()]
