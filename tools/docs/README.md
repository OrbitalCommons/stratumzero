# Manual tooling

| File | Purpose |
|---|---|
| `build_manual.sh [VERSION] [OUT.pdf]` | `docs/manual.md` → PDF: pandoc to HTML, then Chrome prints it with `manual.css`. Adds a cover page (version, date, commit) and page footers. Used by `.github/workflows/manual.yml`. |
| `manual.css` | Print stylesheet. |
| `oled_png.py SRC DST` | Turns the OLED screens written by `oled_gallery` into PNGs. |

**Releasing the manual.** It ships with every release: a tag `vX.Y.Z` runs
`.github/workflows/release.yml`, which builds `StratumZero-manual-vX.Y.Z.pdf` alongside the
firmware image and the update tool. Pull requests that touch the manual get the PDF as a
run artifact.

**Refreshing the pictures** after a display or web-page change:

```sh
cd firmware
cargo run --release -p stratumzero-sim --bin oled_gallery -- /tmp/oled
uv run --with pillow python ../tools/docs/oled_png.py /tmp/oled ../docs/img/manual/oled
```

The web-page screenshots in `docs/img/manual/web-*.png` are taken from the host simulator
(`firmware/scripts/run_host_sim.sh`) in a browser.
