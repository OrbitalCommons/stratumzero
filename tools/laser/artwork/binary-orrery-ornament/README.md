# binary-orrery-ornament

Parametric laser-cut & engrave SVG generator for a two-layer circular celestial ornament: two binary stars on intersecting elliptical orbits cradling a central ringed planet, framed by symmetric spiral swirls.

All personal initials and inscription strings are passed on the command line—nothing personal is hardcoded in source.

## Requirements

- Python 3.9+ (stdlib only)
- `inkscape` (1.2+) on `PATH` (used headlessly for exact boolean union/difference of the papercut layer and converting all text to vector outlines)

## Usage

### 1. Fit inside a 75 mm × 75 mm square blank (45° corner-nested hook)

Rotating the ornament `+45°` nests the hanging bail into the corner so the circle expands to **73.5 mm** inside a 75 mm square stock piece (both sides hang upright once cut):

```bash
./generate_ornament.py \
  --star-left AAA \
  --star-right BBB \
  --planet CCC \
  --line1 "Same sky," \
  --line2 "new constellation." \
  --footer "With love, always" \
  --box-mm 75 \
  --rotate-deg 45 \
  --preview \
  --zip \
  --out-dir ./out
```

### 2. Explicit upright diameter (e.g. 3.5" / 88.9 mm)

```bash
./generate_ornament.py \
  --star-left SOL \
  --star-right LUNA \
  --planet TERRA \
  --line1 "Two orbits," \
  --line2 "one bright world." \
  --diameter-mm 88.9 \
  --rotate-deg 0 \
  --preview \
  --out-dir ./out-89mm
```

Run `./generate_ornament.py --help` for all flags (`--summary`, `--hole-mm`, `--margin-mm`, `--min-bridge-mm`, `--prefix`, etc.).

## Outputs & LightBurn Layers

All SVGs use true **1:1 mm** units with all typography converted to vector paths and the front papercut boolean-unioned into a single non-overlapping compound path.

| File | Layers (LightBurn Color) |
|---|---|
| `<prefix>_wood_back.svg` | **Black (`#000000`)** Fill engrave · **Blue (`#0000ff`)** Line score · **Red (`#ff0000`)** Cut hole & perimeter |
| `<prefix>_wood_cut_only.svg` | **Red (`#ff0000`)** Cut hole & perimeter only |
| `<prefix>_paper_front.svg` | **Red (`#ff0000`)** Unioned papercut · **Blue (`#0000ff`)** Optional front star/planet label etch |
| `<prefix>_paper_front_cut_only.svg` | **Red (`#ff0000`)** Unioned papercut only (no front labels) |

## Assembly Notes

1. Laser `<prefix>_wood_back.svg` with the wood **back-side up** (Black Fill → Blue Score → Red Cut) so engraving and cutout stay dead-center in one pass.
2. Paint/gild the blank front wood face (or cut a matching gold cardstock disc from `<prefix>_wood_cut_only.svg`).
3. Apply double-sided adhesive sheet (e.g. 3M 467MP) to the back of dark cardstock, cut `<prefix>_paper_front.svg`, and register via the top hanging hole.
