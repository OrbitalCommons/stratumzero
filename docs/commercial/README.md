# StratumZero commercial & procurement kit

B2B product collateral, procurement templates, and launch content for **StratumZero**
(OrbitalCommons). All technical numbers are drawn directly from
[`docs/manual.md`](../manual.md) and [`boards/stratumzero/case/`](../../boards/stratumzero/case/).

## Product lineup & pricing

| SKU | Tier | Price | Availability | Notes |
|---|---|---|---|---|
| `SZ-A-EA` | **Early Access (Rev A)** | **\$3,000** | Limited to 50 serialized units (`SZ-A-0001`–`SZ-A-0050`) | Laser-marked PA-CF enclosure, 10 MHz (100 ns tick) timebase, bench-verified acceptance sheet, eligible for upgrade credit toward Pro. |
| `SZ-B-PRO` | **Pro Edition (CNC Aluminum)** | **\$6,000** | Next production line | Bead-blasted black-anodised 6061-T6 aluminum enclosure, Rev B improvements (80 MHz PLL timebase, shielded OCXO/Wi-Fi, holdover), 2-year traceable calibration certificate. |
| `SZ-CAL-2Y` | **Traceable Recalibration** | **\$950** | Biennial renewal (tied to laser-etched `CAL DUE`) | Full as-found / as-left timing, trigger, and optical LED delay characterization with updated calibration certificate and new `CAL DUE` record. |

## Files in this directory

| File | Purpose | PDF target |
|---|---|---|
| [`datasheet.md`](datasheet.md) | 1-page B2B instrument datasheet (specs, uncertainty budget, SKUs, procurement) | `build/docs/StratumZero-datasheet.pdf` |
| [`sole-source-justification.md`](sole-source-justification.md) | Ready-to-paste sole-source procurement justification for universities, national labs, and enterprise R&D | `build/docs/StratumZero-sole-source-justification.pdf` |
| [`calibration-certificate-template.md`](calibration-certificate-template.md) | Sample traceable calibration certificate (matches backplate `SERIAL` / `MAC` / `MADE` / `CAL DUE` / `WI-FI` fields) | `build/docs/StratumZero-calibration-certificate-sample.pdf` |
| [`early-access-landing-and-outbound.md`](early-access-landing-and-outbound.md) | Landing page / reservation copy + 3 vertical-specific B2B outbound templates (Robotics/AV, SSA/Astro, ICVFX/Vision) | — |
| [`camera-latency-benchmark-post.md`](camera-latency-benchmark-post.md) | Flagship technical benchmark post draft + Python decoder snippet for HN, ROS Discourse, LinkedIn, X, and Time-Nuts | — |

## Building print-ready PDFs

```bash
tools/docs/build_commercial.sh
```

Uses the same `pandoc` + headless Chrome/Chromium pipeline as [`tools/docs/build_manual.sh`](../../tools/docs/build_manual.sh) and writes 1-page Letter PDFs into `build/docs/`.
