# StratumZero: validation, test and calibration plan

The plan for beta bring-up and timing validation of the GPS optical time
calibrator: MAX-M10S GNSS, AOC97 10 MHz OCXO, iCE40 timestamping, a 4 × 16 LED
binary word (1/65536 s per LSB), SMA trigger IN/OUT, USB-C power, and an
ESP32-S2 HTTP API and NTP server. Beta boards arrive the week of 2026-10-20.
Written 2026-10-20; web sources were retrieved the same day.

| Document | Contents |
|---|---|
| [master-clock.md](master-clock.md) | Time Machines product survey. Recommendation: **TM3000A** plus antenna, splitter and cables. How the reference is used; DUT-vs-reference GNSS cross-check on a shared antenna |
| [calibration-strategy.md](calibration-strategy.md) | Precision floor of the beta board (10 MHz ticks: ≈30 ns single-shot, ≈10–20 ns timescale, display ≈30–45 ns, camera-limited at ≈1 µs/frame), error sources, reference selection (ZED-F9T + TAPR TICC, TM3000A for NTP/10 MHz), per-unit calibration and runtime discipline, upgrades that move the floor. |
| [webcam-method.md](webcam-method.md) | Camera physics (exposure integration, rolling shutter), the 16-bit decode with sub-LSB fit, tying frame timestamps to the reference, measurements (a)–(f), camera settings and models, error budget, Python sketch |
| [test-plan.md](test-plan.md) | Staged bring-up S0–S14 with pass/fail limits, instruments and signal levels, connection diagrams, bench BOM with prices, data recording, open issues |
| [adapter-boards.md](adapter-boards.md) | A1 REF-DIST, A2 CAM-IO, A3 REF-WORD, A4 PWR-HARNESS, A5 antenna split (buy), A6 probe access (buy); build order |

## One-page overview

```mermaid
flowchart LR
    subgraph REF["Reference"]
      ANT["Outdoor GNSS antenna"] --> SPL["Splitter<br/>DC-pass / DC-block"]
      SPL --> TM["TM3000A<br/>PPS ±20 ns, 10 MHz, PTP, NTP"]
    end
    TM --> A1["A1 REF-DIST<br/>5 V PPS ×3, 10 MHz ×2, ref LED"]
    SPL -->|"DC-blocked"| DUT["DUT calibrator"]
    A1 -->|"PPS 5 V"| DUT
    A1 --> TICC["TAPR TICC"]
    A1 --> SCOPE["Scope"]
    DUT -->|"J7 out"| TICC
    DUT -->|"LED word"| CAM["Camera(s)<br/>B0332 / Pi GS / Blackfly"]
    PDIODE["Photodiode"] --> SCOPE
    DUT -.->|"LED"| PDIODE
    TM -->|"PTP"| PC["Analysis PC (I210)"]
    CAM --> PC
    DUT -.->|"Wi-Fi API + NTP"| PC
    TICC --> PC
```

**Measurement strategy.** Every timing quantity is measured in at least two
independent ways. The camera-free ones come first:

| Quantity | Ground truth | Second method | Provisional target |
|---|---|---|---|
| DUT GNSS PPS vs UTC | TICC vs TM3000A PPS (shared antenna) | TIM-TP qErr consistency | mean < 100 ns, p99 < 150 ns |
| Display vs UTC | Photodiode on the all-off edge (0xFFFF→0x0000) vs reference PPS | Webcam: differential (reference word in frame) and absolute (strobe/trigger) | \|δ\| < 1 µs, camera within 1 µs of the photodiode |
| Trigger-in | Reference PPS → J6, FPGA event vs integer second | TIM-TM2 on the same edge | stable ±50 ns RMS after calibration |
| Trigger-out | J7 vs reference PPS (TICC) | J7→J6 loopback | \|mean\| < 200 ns, RMS < 50 ns |
| NTP server | PC PTP-locked to the TM3000A, NTP queries over Wi-Fi | TM3000A NTP side-by-side | median \|θ\| < 1 ms |
| OCXO holdover | TICC on J7 1 Hz (tick space) and on the photodiode | DUT's view of reference PPS on J6; webcam | < 15 µs after 1 h, < 100 µs after 24 h |
| External device latency | Webcam decode of the LED word vs host PTP time | Trigger-out stimulus / GPIO into J6 | distribution to ≲ 0.1 ms |

## Key decisions

- **Master clock:** TM3000A ($999.99, in stock). It is the only Time Machines
  unit with PPS + 10 MHz, multi-GNSS and GbE hardware-timestamped PTP. The
  TM2500C is GPS-only and back-ordered to November.
- **Cameras:**
  - Arducam B0332 (OV9281 mono global shutter, UVC, 120–210 fps) as the instrument;
  - Raspberry Pi Global Shutter camera (documented 1.8 V XTR trigger) for
    hardware-triggered exposures;
  - Blackfly S BFS-U3-04S2M-C (strobe output) as the optional upgrade;
  - any rolling-shutter webcam as the example "device to calibrate".
- **Exposure ≤ 100–250 µs.** Simulation shows decode precision is ~0.6–1.2 µs
  per row-frame at 100 µs, but ~8–20 µs at 1 ms.
- **Build A1 first.** Buy the splitter and PCBite. Prefer a golden beta unit
  with external-PPS gateware over building A3.

## Findings to resolve (details in test-plan.md §19)

1. **Tick rate:** the ABI says 80 MHz; the timing doc says 10 MHz/100 ns. Read
   `TICK_HZ` at S3.8.
2. **`PHASE_INC = round(2^48/TICK_HZ)`** leaves up to 142 ppb of rate error at
   80 MHz. Harmless with `pps_align`, but it gives ~0.5 ms/h in holdover unless
   firmware dithers PHASE_ADJ or the gateware widens the accumulator.
3. **Holdover display policy:** the display blanks in holdover, so a labelled
   test mode is needed for S13.4.
4. **BT1 retention** is documented as both ~3 weeks and ~1.5 days. Measure it.
5. **The firmware API schema is not published.** Endpoint fields used here are assumptions.
6. **Never terminate J7 in 50 Ω** (~60 mA through 33 Ω). Never share a DC-pass
   splitter port with the DUT's non-current-limited antenna bias.

## Conventions

- **Verified** facts cite a URL (retrieved 2026-10-20) or a repo document.
  **Calculated** values state their inputs. **Assumptions** are labelled and
  have a test that replaces them.
- All limits are *provisional* for beta.
- Data goes under `validation/data/<board>/<date>/` as JSON lines (see test-plan.md §17).
- No purchases, uploads or hardware actions were made in preparing these documents.

## This week (suggested)

1. Order the TM3000A, antenna, cables, splitter, TICC, PCBite, KM003C, I210 and
   2 × B0332. Send A1 to JLC.
2. Boards arrive: S0 inspection on all boards, then S1–S2 on board B1 with the
   existing module firmware.
3. With bring-up firmware and ABI 1.0 gateware: S3–S8 on B1.
4. When the reference and A1 arrive: S6.8 and S9–S11 on B1. Start the 24 h soak
   for S13.4.
