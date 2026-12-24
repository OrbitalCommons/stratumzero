# OLED adapter

Mounts the 25 x 27 mm 0.96-inch OLED module (holes about 21.0 x 23.0 mm) on the
carrier's 23.30 x 23.80 mm display holes, 4.75 mm above the carrier. One part, printed
twice; the second is the first turned 180 degrees. Pegs go down through the carrier and
up through the display and are melted over with a soldering iron.

| File | What |
|---|---|
| `oled-adapter-bar-print.stl`, `oled-adapter-bar.step` | A bar across each end of the display, arched over the 4-pin header. Prints on its long edge with one 10 mm bridge. |
| `oled-adapter-rail-print.stl`, `oled-adapter-rail.step` | The alternative with no bridge: a rail down each side of the display. |
| `oled_adapter_bar.py`, `oled_adapter_rail.py` | CadQuery sources; each header explains the geometry and how to run it. |
| `oled-adapter-plan.png` | Plan of the bar version in place. |

The print STLs are already in print orientation and need no supports.

The display's hole positions were measured from a photograph, so the display pegs are
deliberately loose (0.35 mm). With this display the case's display opening sits 0.85 mm
lower than first drawn; the case files here already include that.
