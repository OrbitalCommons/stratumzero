# GPS time calibrator case

Two-colour FDM case for the calibrator carrier. Source:
`calibrator_case.dsl` (yapCAD DSL, built with the yapCAD Portal plugin). Commands: `SHELL`, `WINDOWS`, `PLATE`, `BOARD`, `PREVIEW`.

![Front (window face) and top](case-front.png)
![Top wall honeycomb](case-top-wall.png)
![Connector side](case-connectors.png)
![Base with the tripod insert](case-base.png)

**Orientation in use:** the window face is the *front* (toward the camera),
the board's top edge (module side) is *up*, the connectors are on the
*right*, and the thick base at the bottom carries a 1/4-20 tripod insert.

Rendered from `PREVIEW`, which returns the parts as a list so each keeps its print colour.

## Parts

| File | Colour | Notes |
|---|---|---|
| `stl/calibrator_case_shell_dark.stl` | dark | Shell, 187.1 wide x 111.2 tall x 16.6 deep. Close-packed honeycomb (3.0 mm hexes, 1.0 mm webs) all the way around the edge walls (top, base, left and between the connectors on the right): hexes between the back plate and the front skin go through, the rest are 1 mm blind; connectors, the PPS window and the tripod insert keep solid surrounds. 8 mm base with the tripod insert |
| `stl/calibrator_case_windows_clear.stl` | clear | 65 windows, 0.6 mm thick: 64 x 4.0 mm discs over the display LEDs, and a 3.5 mm disc in the right wall between J7 and J5 for the edge-facing PPS LED (D74) |
| `stl/calibrator_case_backplate_dark.stl` | dark | Back plate, 3 mm, plain (no vents), with countersunk standoffs and a blind pocket for the H1 clamp nut |

All three share one coordinate frame (KiCad x, -y; Z = 0 at the board top), so
they line up when loaded together.

## Printing

- **Shell + windows:** load both STLs as *parts of one object*, give the
  windows the clear filament, then flip the object 180 degrees so the top face
  is on the bed. The top windows become the first 0.6 mm (three 0.2 mm layers),
  so they come out flat and flush; the PPS window is a short clear plug at the
  outside of the right wall. The 7.2 mm SMA holes and the USB opening print
  as small horizontal holes without supports.
- **Back plate:** print countersinks down (outside face on the bed is fine:
  the countersinks are 90 degree cones).
- Each display LED sits under a dark 4.4 mm round light tube that stops 1.6 mm
  above the board, so neighbouring bits do not bleed into each other.

## Hardware

- Corner bosses: 2.6 mm pilot holes, 7 mm deep, to tap M3 (default). Print the
  shell with 4+ perimeters so the bosses are solid, run an M3 tap through
  slowly, and don't overtighten; good for occasional opening. For frequent
  opening rebuild with `tapped=false` for 4 x M3 x 5.7 heat-set inserts
  (4.0 mm holes, 6.5 mm deep).
- 4 x M3 x 12 countersunk screws (ISO 10642 / DIN 7991)
- 1 x 1/4-20 heat-set insert, up to 6.5 mm long, pressed into the centre of
  the base from below. The hole is blind (8.0 mm x 6.5 mm) inside the 8 mm
  base, so a tripod screw cannot reach the board. Set `tripod_hole` to your
  insert's recommended hole diameter before printing.
- Module clamp at H1 (M3, 3.2 mm holes): 1 x M3 x 8 button head (ISO 7380)
  and 1 x M3 nut (ISO 4032, 2.4 mm). The stack is module 1.0 + spacer 2.0 +
  carrier 1.6 = 4.6 mm, leaving 3.4 mm below the board for the nut and tail;
  a 1.6 mm blind pocket (8.2 mm dia) in the plate's inner face gives 4.0 mm.
  The button head (1.65 mm) sits well under the front skin.

## Assembly

1. Tap the four corner bosses M3 (or set the inserts if built with `tapped=false`).
2. Turn the shell upside down. Hold the board component-side down with its left
   end raised 4-10 degrees (about 13-30 mm), push the three SMA barrels (J6 IN,
   J7 OUT, J5 GPS) out through the round holes in the right wall, then swing the
   left end down so the board presses flush onto the four bosses. The USB-C
   receptacle lines up with its opening.
3. Fit the back plate.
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
- Fit: `clr` (board to wall, 0.4), `plate_clr` (0.3), `insert_d` (4.0).
