# StratumZero case, CNC version

Machined aluminium variant of the printed case in `../calibrator_case.dsl`, which is
unchanged. Same outside size (187.1 x 111.2 x 16.6 mm), same board mounting, same
assembly. Source: `calibrator_case_cnc.py` (CadQuery).

| File | Part |
|---|---|
| `calibrator_case_cnc_shell.step` | Front shell, about 226 g in 6061 |
| `calibrator_case_cnc_backplate.step` | Back plate with four standoff pads, about 148 g |

Not yet quoted, machined or test-fitted.

## What differs from the printed case

- **Vents:** the honeycomb is gone. Two rows of drilled holes run through the base and
  the top wall: 2.5 mm in front of the board, 2.0 mm behind it, 6 mm pitch (48 in the
  base, 54 in the top). Set `TOP_VENTS = False` to drop the top rows and save a setup.
- **LED shroud:** each LED has one straight 4.0 mm hole through the bar and the front
  skin. The bars stop 1.2 mm above the board: the tallest part there (the LED, 0.9 + 0.1
  mm) plus twice a 0.1 mm clearance. The printed case stops at 1.6 mm.
- **Clear parts:** no inserts. The 64 LED holes and the 3.5 mm PPS hole in the right
  wall are left open, to be back-filled with clear epoxy.
- **Corners:** 3 mm cutter radius in the cavity, with a 3.2 mm dog-bone relief at each
  of the board's square corners. The reliefs show as small notches beside the back
  plate's corners.
- **Screw bosses:** merged into the cavity corners and tapped directly.
- **Labels:** none in the model. Tags and labels are laser-marked after anodising.

## Order notes for the machinist

- Material 6061-T6. Finish: bead blast, black anodise (Type II).
- Threads, both in the shell, cut before anodising and masked or chased afterwards:
  - 4 x M3x0.5, 6 mm deep, in the corner blocks from the back (model: 2.5 mm x 7 mm).
  - 1 x 1/4-20 UNC, 5.5 mm deep, in the centre of the base (model: 5.1 mm x 6.5 mm,
    blind: 1.5 mm of wall is left behind it).
- Back plate: 4 x 90 degree countersinks for M3 ISO 10642 screws, on the outside face.
- General tolerance ISO 2768-m. Break outside edges 0.2 mm.
- Setups for the shell: back (cavity, bars, all front holes), right side (SMA, USB-C,
  PPS), base (tripod, vents), top (vents, optional).

## Checks

- Shell and plate are each one valid solid and do not overlap.
- Against `fab/calibrator.step`: the plate is clear. The shell's bars overlap the 64
  capacitors beside the LEDs by 0.05 mm, but only because the STEP draws those 0805s
  1.25 mm tall. The fitted part (CL21C470JBANNNC) is 0.65 +/- 0.10 mm, which leaves
  0.45 mm.
- Thin sections: 0.6 mm of skin over the J8 pin pocket, 2.0 mm between LED holes,
  1.7 mm of wall at each dog-bone.

## Open questions

- **Wi-Fi.** The module's antenna would be inside a closed aluminium box. Expect the
  link to be badly attenuated unless the antenna is brought outside (a bulkhead
  connector hole) or a non-metal window is added. Neither is in the model.
- **Display.** The OLED aperture is 0.85 mm lower than first drawn, to suit the
  25 x 27 mm display on its adapter (measured on a printed case, 2026-12-23). The pin
  pocket is where it was. Neither has been checked on a machined part.
- **Shorts.** Anodise is an insulator but scratches. The bars sit 0.2 mm above the
  tallest LED, and the board is clamped between metal faces at its four corners.
