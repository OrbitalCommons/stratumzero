# StratumZero case

Single-colour FDM case for the calibrator carrier. Source:
`calibrator_case.dsl` (yapCAD DSL, built with the yapCAD Portal plugin). Commands: `SHELL`, `LEDBLOCK`, `DIFFUSER`, `WINDOWS`, `PLATE`, `BOARD`, `PREVIEW`.

The four renders below predate the separate LED block (2026-12-18). The outside of the case is the same, except that the LED holes and the PPS hole are now open.

![Front (window face) and top](case-front.png)
![Top wall honeycomb](case-top-wall.png)
![Connector side](case-connectors.png)
![Base with the tripod insert](case-base.png)

**Orientation in use:** the window face is the *front* (toward the camera),
the board's top edge (module side) is *up*, the connectors are on the
*right*, and the thick base at the bottom carries a 1/4-20 tripod insert.

Rendered from `PREVIEW`, which returns the parts as a list so each keeps its print colour.

Printed and fitted on 2026-12-23 in this form: separate LED block, open LED and PPS
holes, and the display opening 0.85 mm lower than first drawn (it was clipping the bottom
of the picture on the 25 x 27 mm display; see `oled-adapter/`).

A machined aluminium version of the same case is in `cnc/` (not yet made). Each tagged
release carries all of these files as `stratumzero-case-vX.Y.Z.zip`.

## Parts

| File | Colour | Notes |
|---|---|---|
| `stl/calibrator_case_shell_dark.stl` | dark | Shell, 187.1 wide x 111.2 tall x 16.6 deep. Close-packed honeycomb (3.0 mm hexes, 1.0 mm webs) all the way around the edge walls (top, base, left and between the connectors on the right): hexes between the back plate and the front skin go through, the rest are 1 mm blind; connectors, the PPS window and the tripod insert keep solid surrounds. 8 mm base with the tripod insert |
| `stl/calibrator_case_ledblock_dark.stl` | dark, opaque | LED block: one 4.4 mm bore per display LED, with a tab and a countersunk M2 hole at each corner. 110.8 x 49.1 x 5.8 mm overall. Screws to four bosses under the front skin and clamps the diffuser sheet. Its underside is 1.6 mm above the board |
| (cut by hand) | diffuser sheet | A plain 98 x 44 mm rectangle, 0.3 to 0.5 mm thick. No holes |
| `stl/calibrator_case_backplate_dark.stl` | dark | Back plate, 3 mm, plain outside face (no vents), inner-face 1.4 mm honeycomb stress-relief pockets, built-in 0.4 mm breakaway corner mouse-ears, countersunk standoffs, and a blind pocket for the H1 clamp nut |

All three share one coordinate frame (KiCad x, -y; Z = 0 at the board top), so
they line up when loaded together.

## Printing

- **Shell:** one material. Flip it 180 degrees so the front face is on the bed
  (`export/calibrator_case_front_shell.3mf` is already flipped). The 7.2 mm SMA
  holes, the PPS hole and the USB opening print as small horizontal holes without
  supports.
- **LED block:** print `export/calibrator_case_ledblock.3mf` as it is, underside on
  the bed. The 64 bores are vertical; no supports. Use an opaque dark filament so
  neighbouring bits do not bleed into each other.
- **Back plate:** print `export/calibrator_case_backplate.3mf` as it is,
  countersinks down (outside face on the bed; the countersinks are 90 degree
  cones). The inner face has 1.4 mm honeycomb stress-relief pockets (leaving a
  1.6 mm flat outer skin) and four 0.4 mm breakaway corner mouse-ears (22 mm dia,
  215.7 x 134.2 mm total footprint) to keep PA-CF and other high-warp filaments
  flat on the bed. Trim the four ears flush with flush cutters or a blade before
  fitting the plate into the shell.
- The shell has plain 4.0 mm holes through the front skin over the LEDs, four 5 mm
  bosses under the skin for the block's screws, and an open 3.5 mm hole in the right
  wall for the PPS LED. There are no clear printed parts.

## Hardware

- Corner bosses: 2.6 mm pilot holes, 7 mm deep, to tap M3 (default). Print the
  shell with 4+ perimeters so the bosses are solid, run an M3 tap through
  slowly, and don't overtighten; good for occasional opening. For frequent
  opening rebuild with `tapped=false` for 4 x M3 x 5.7 heat-set inserts
  (4.0 mm holes, 6.5 mm deep).
- 4 x M3 x 12 countersunk screws (ISO 10642 / DIN 7991)
- 4 x M2 x 6 countersunk screws (ISO 10642) for the LED block
- 1 x 1/4-20 heat-set insert, up to 6.5 mm long, pressed into the centre of
  the base from below. The hole is blind (8.0 mm x 6.5 mm) inside the 8 mm
  base, so a tripod screw cannot reach the board. Set `tripod_hole` to your
  insert's recommended hole diameter before printing.
- Module clamp at H1 (M3, 3.2 mm holes): 1 x M3 x 8 button head (ISO 7380)
  and 1 x M3 nut (ISO 4032, 2.4 mm). The stack is module 1.0 + spacer 2.0 +
  carrier 1.6 = 4.6 mm, leaving 3.4 mm below the board for the nut and tail;
  a 1.6 mm blind pocket (8.2 mm dia) in the plate's inner face gives 4.0 mm.
  The button head (1.65 mm) sits well under the front skin.

## LED block and diffuser

1. Cut a 98 x 44 mm rectangle of diffuser sheet.
2. Lay the sheet on the top of the block. The raised corner tabs hold its ends and the
   four low lips hold its long edges.
3. Shell face down. Lower the block, sheet side down, onto the inside of the front skin
   so the four bosses enter the pockets in the tabs.
4. Drive four M2 x 6 countersunk screws (ISO 10642) into the bosses from the board
   side. The pilot holes are 1.7 mm: the screws cut their own thread in PETG, or tap M2
   first. About 3 mm of thread engages, so stop when the heads are flush.

The lips are 0.3 mm high, so a sheet thinner than that is held but not clamped. For a
sheet thicker than 0.5 mm rebuild `LEDBLOCK` with `diff_t` set to its thickness, or the
block sits too close to the board.

Options: `SHELL` with `led_block=false` gives the earlier printed-in tubes; `WINDOWS`
with `led_windows=true` and `pps_window=true` gives the earlier clear inserts.

## Assembly

1. Tap the four corner bosses M3 (or set the inserts if built with `tapped=false`).
2. Turn the shell upside down. Hold the board component-side down with its left
   end raised 4-10 degrees (about 13-30 mm), push the three SMA barrels (J6 IN,
   J7 OUT, J5 GPS) out through the round holes in the right wall, then swing the
   left end down so the board presses flush onto the four bosses. The USB-C
   receptacle lines up with its opening.
3. Trim the four breakaway corner mouse-ears flush off the back plate (if
   printed with `brim_ears=true`) and fit the plate into the shell.
4. Drive the four countersunk screws through plate, standoffs and board into
   the inserts.

## Fit checks (2026-10-14)

Checked with manifold booleans against `fab/calibrator.step` component
envelopes and the real `SMA_Amphenol_132289_EdgeMount.step` geometry:

- No overlap between shell or plate and the board or any component.
- SMA barrels and flanges clear the 7.2 mm holes by at least 0.15 mm.
- Insertion path simulated (board tilted 3.5-10 degrees, slid out along the
  barrel axis, then swung flat): no collisions. A 0.6 mm relief behind each
  SMA flange's lower half keeps it off the wall while tilted.
- Shell, plate and windows are watertight; windows exactly fill the window
  holes.
- Clearances: J8 header pin tips (8.6 mm) sit in a pocket in the skin; OLED
  glass is 1.8 mm under the skin with an open aperture over it; module and OCXO
  have more than 3 mm.

Not checked: the ESP32/FPGA module's own parts are modelled as a 4.6 mm box,
and the H1 head assumes an ISO 7380 button head (1.65 mm).

## Options (DSL parameters)

- `oled_open=false` puts a clear window over the OLED instead of an opening
  (pass the same flag to `WINDOWS`).
- `labels=true` engraves USB / IN / OUT / GPS / PPS into the top. It is
  off by default because yapCAD 1.1.0's `engrave_text` leaves about 45
  non-manifold edges (most slicers repair them) and `text_solid` cannot be
  called (its checker and runtime disagree on the argument count).
- `PLATE` anti-warp options: `relief=true` (1.4 mm deep inner-face honeycomb
  pockets, `relief_depth`, `relief_r`, `relief_web`) and `brim_ears=true`
  (0.4 mm tall, 11 mm radius corner mouse-ears on the bed face, `ear_r`,
  `ear_t`). Set either to `false` to rebuild without them.
- Fit: `clr` (board to wall, 0.4), `plate_clr` (0.3), `insert_d` (4.0).
