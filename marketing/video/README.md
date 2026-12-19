# StratumZero launch film

A 78 s, 1080p30 launch video for StratumZero, OrbitalCommons' first hardware release.
Everything is generated: `music.py` synthesizes the soundtrack (120 BPM, 39 bars; see its header for how the score is built on the device's time word),
`film/film.js` draws any instant of the film in a browser page (2D type and diagrams, plus
the real board model with its LEDs showing the time word), `capture.cjs` screenshots every
frame, and `build.sh` assembles `build/stratumzero-launch.mp4`.

```sh
./build.sh                      # about 5 minutes; SITE=... points at the site checkout
node capture.cjs stills 14 37   # preview single moments -> build/stills/
```

Preview live by serving this directory and opening `film/index.html?play` (or `?t=37`).

The claims come from `validation/calibration-strategy.md` and `validation/webcam-method.md`:
30 ns RMS GNSS pulse, 100 ns ticks, a 15.26 µs LSB, about 5 µs per frame from fitting the
part-lit bits at short exposures, and the line-time fit across the four LED rows.
