# Laser marking

Everything known so far about marking StratumZero cases on the ComMarker Omni X.

## Machine

- **ComMarker Omni X**, a UV (355 nm) galvo laser.
- Controller on USB: product `SEA-LASER`, vendor `SEATHINKING`, id `04b4:1004`
  (a Cypress FX2-based BSL / SeaCAD board, also described as BSL DBK2JP).
- USB layout, read from the descriptors only (nothing was ever sent to it): one
  configuration, one vendor-specific interface (class 255), four bulk endpoints of 512
  bytes: OUT `0x02`, IN `0x84`, OUT `0x06`, IN `0x88`. No serial port.
- Lenses on hand: 70 x 70 mm and 250 x 250 mm.
- Focal distance: 141 mm for the 70 mm lens and 221 mm for the 150 mm lens (given).
  For the 250 mm lens the straight line through those gives about 321 mm; that figure
  is extrapolated, not measured.

## Software

- **LightBurn** drives it as device type **BSLFiber** (Pro licence, no macOS driver).
  Device settings as used: laser type UV/YAG, field 70 mm, PWM on (20 to 200 kHz), UV
  pulse limits 1 to 50 ns, tickle on (1 us, 5 kHz), door protect on input 1 (reads one
  way with the lid shut and flips when it opens), framing required before start.
- No lens correction (COR) file is loaded and no vendor configuration was imported, so
  sizes and squareness are uncalibrated.
- On a UV laser LightBurn's Power field is greyed out and does nothing. Output is set
  by Frequency and Q-Pulse Width together; a 50 ns pulse at 200 kHz gave only a faint
  blue glow and no mark.
- MeerK40t 0.9.91 is installed on the Mac but its galvo driver is for EZCAD2 (JCZ)
  boards, not this one.
- OpenGalvo (github.com/willherr72/opengalvo) targets this controller family; it is a
  one-person project with no release, and has not been tried.

## Settings that mark (found 2026-12-18)

70 mm lens, head at 141 mm, LightBurn fill layer:

| Setting | Value |
|---|---|
| Speed | 250 mm/s |
| Frequency | 20 kHz |
| Q-Pulse Width | 25 ns |
| Mode | Fill, bi-directional, no cross-hatch |
| Line interval | 0.1 mm |
| Passes | 1 |

The material these were found on, and whether the mark came out light or dark, are not
recorded. They have not been tried with the 250 mm lens.

## Artwork

`front_panel.py` writes SVGs at 1:1 in millimetres. Its header describes every option.

- **Front:** a field of stars over the whole face, holes included, running 3 mm past
  every edge, so nothing needs aligning. Mark the bare shell before anything is fitted
  behind the holes. About 193 x 117 mm: needs the 250 mm lens.
- **Back:** the logo, an icon beside each connector (USB trident, arrows for trigger in
  and out, a satellite for GPS), a 58 x 45 mm data plate with five fields, and a QR
  code to `https://orbitalcommons.github.io/projects/stratumzero/manual/` (live, checked
  2026-12-23). The page is the plate as seen from behind.

SVG top-level groups are structured so each section can be selected or toggled as one
unit in LightBurn (and nested sub-groups keep words, icons, and logo marks intact even
after ungrouping):

- **Back plate:** `connectors` (`connector-usb`, `connector-in`, `connector-out`,
  `connector-gps`), `logo` (`logo-mark`, `logo-wordmark`), `data-plate`
  (`data-plate-frame`, `row-serial`..`row-wifi`, each with `label-*` and `value-*`),
  `qr-block` (`qr-code`, `qr-caption`), and `reference` (`ref-outline`, `ref-screw-holes`,
  red hairlines, not to be marked).
- **Front panel:** `pattern` (blue fills, the star field), `apriltags` (`tag-0`..`tag-3`,
  only with `--tags`), and `reference` (`ref-outline`, `ref-led-holes`,
  `ref-oled-opening`).

All engrave groups default to black (`#000000`, LightBurn C00) so they share one set of
laser parameters. Pass `--color-groups` to assign each back-plate group a distinct
LightBurn layer colour (`data-plate` `#000000` C00, `logo` `#00e000` C03, `qr-block`
`#ff8000` C05, `connectors` `#00e0e0` C06) for one-click Output toggles in Cuts/Layers.
Note that LightBurn keeps its own saved layer settings per colour slot, so verify each
used layer is set to **Fill**, **Fill all shapes at once** (or **Fill groups together** —
*"Fill shapes individually"* will double-expose nested `--mark light` QR islands),
**Passes = 1**, and **Cross-hatch = off**.

`--mark light` (the default) suits a surface the laser lightens; `--mark dark` inverts
the QR code for a material it darkens.

### Checked-in templates

`templates/stratumzero-front-template.svg` and `templates/stratumzero-back-template.svg`
show the design with placeholders where a unit's own values go. They are for review and
for seeing what a change to the script does; they are not for marking a case.

| Field on the back plate | Path id in the SVG | Placeholder | A real value |
|---|---|---|---|
| SERIAL | `field-serial` | `SZ-A-XXXX` | `SZ-A-0003` |
| MAC | `field-mac` | `XX:XX:XX:XX:XX:XX` | `E8:3D:C1:42:35:84` |
| MADE | `field-made` | `YYYY-MM` | `2026-12` |
| CAL DUE | `field-caldue` | `YYYY-MM-DD` | `2028-12-29` |
| WI-FI | `field-wifi` | `StratumZero-XXXXXX` | `StratumZero-423585` |

Each placeholder is as long as the real value, and the script refuses any value wider
than the plate. All text is drawn as outlines, so the placeholders cannot be edited as
text: make a unit's files with the script instead.

Everything else on the back is the same for every unit: logo, icons, captions, frame and
QR code. The front has no text, but its star field is seeded from the serial number, so
each unit's stars differ; the template shows the field seeded with `SZ-A-XXXX`.

Regenerate the templates after changing the script, and check that nothing else moved:

```sh
uv run --python 3.12 --with moms-apriltag --with matplotlib --with numpy --with shapely --with segno \
    python tools/laser/front_panel.py --template
git diff --stat tools/laser/templates
```

The output is byte-for-byte repeatable with the same library versions. The checked-in
files were made with matplotlib 3.11.2, numpy 2.5.5, shapely 2.2.0 and segno 1.6.6; a
different matplotlib or shapely can change the outlines in the last decimal place.

### Files for one unit

```sh
uv run --python 3.12 --with moms-apriltag --with matplotlib --with numpy --with shapely --with segno \
    python tools/laser/front_panel.py SZ-A-0003
```

This writes `SZ-A-0003-front-panel.svg` and `SZ-A-0003-back-plate.svg` to
`tools/laser/out/`, each with a `-preview.svg` showing how the marked face should look.
The MAC address and production date come from `devices/ledger.csv` (columns `mac` and
`built`); for a unit that is not in the ledger yet, pass `--mac` and `--date`. The
calibration due date is two years from the day the files are made, unless `--cal-due`
gives another; make a unit's files on the day it is marked, or pass the date. The
network name is worked out from the MAC: `StratumZero-` plus its last six digits plus
one. Unit files are not checked in.

## Not yet done

- No case has been marked with this artwork.
- The 250 mm lens needs its own focus and settings test.
- The QR code's 0.6 mm cells have not been tried at a 0.1 mm line interval.
