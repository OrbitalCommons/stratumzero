# StratumZero launch film

An 82 s, 1080p30 launch video for StratumZero, OrbitalCommons' first hardware release.
Everything is generated: `prep_case_assets.py` builds the 3D enclosure GLBs and UV-laser
front/back textures from `boards/stratumzero/case/` and `tools/laser/`, `music.py`
synthesizes the soundtrack (120 BPM, 41 bars; see its header for how the score is built on
the device's time word), `film/film.js` draws any instant of the film in a browser page
(2D type and diagrams, the assembled laser-marked enclosure, a 5-layer exploded assembly
transition, and bare-PCB component close-ups with live LEDs and OLED), `capture.cjs`
screenshots every frame, and `build.sh` assembles `build/stratumzero-launch.mp4`.

```sh
./build.sh                      # SITE=... points at the site checkout
node capture.cjs stills 15.6 24.6 64.5  # preview single moments -> build/stills/
```

Preview live by serving this directory and opening `film/index.html?play` (or `?t=37`).

The claims come from `validation/calibration-strategy.md` and `validation/webcam-method.md`:
30 ns RMS GNSS pulse, 100 ns ticks, a 15.26 µs LSB, about 5 µs per frame from fitting the
part-lit bits at short exposures, and the line-time fit across the four LED rows.
