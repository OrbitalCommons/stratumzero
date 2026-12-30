# StratumZero — Early Access Landing Page & B2B Outbound Kit

Copy-ready web page text for `orbitalcommons.github.io` (or a dedicated product page)
plus three direct outbound templates calibrated for **\$3,000 Early Access (50 units)**
and the **\$6,000 CNC Aluminum Pro** roadmap.

---

## Part 1: Early Access Landing Page Copy

### Hero

**Eyebrow:** ORBITALCOMMONS · PRECISION TIMING INSTRUMENTATION

**Headline:**
# The clock your camera can’t argue with.

**Subhead:**
StratumZero is a GNSS-disciplined optical and electrical UTC reference built for robotics perception labs, space situational awareness, machine vision, and high-end camera engineering. Point any camera at the 64-LED Gray-code array to measure true glass-to-timestamp latency, rolling-shutter skew, and multi-camera sync directly against UTC—down to 15.26 µs optical steps and 100 ns hardware trigger ticks.

**Primary CTA:** `Reserve Early Access — $3,000 (50 Units Only)`
**Secondary CTA:** `Download 1-Page Datasheet (PDF)` · `Request Formal Quote / PO`

---

### The Problem (Why Teams End Up Building This Themselves)

Every multi-camera, visual-inertial, LiDAR-fusion, satellite-tracking, or virtual-production team eventually hits the same wall: *your host timestamp says frame #4,182 arrived at `14:22:09.104312`, but when did the photons actually hit the sensor?*

- **PTP and NTP only sync computer clocks.** They tell you nothing about sensor exposure midpoint, rolling-shutter readout time, ISP buffering, USB/GigE transport jitter, or driver queue lag.
- **Cinema timecode slates stop at milliseconds.** A \$2,000 SMPTE slate updates at 24–60 Hz—useless when you need to validate a 100 Hz IMU-to-camera offset or a 200 µs rolling-shutter budget.
- **DIY timing rigs burn weeks of senior engineering time.** Cobbling together a GPS module, OCXO, FPGA, LED driver, enclosure, and decoder script costs \$15k–\$30k in loaded engineering time—and still leaves you auditing your own timing bugs.

---

### How StratumZero Solves It

- **64-LED Optical UTC Word (15.26 µs/step):** Four identical vertical rows of 16 LEDs display `floor(65536 × frac(UTC))` in **binary** or **reflected Gray code** (only one column switches per step, so exposures that straddle a transition never glitch by more than 1 LSB). Four rows span 36 mm vertically so a single frame directly exposes rolling-shutter readout rate.
- **Hardware-Only Timing Path:** u-blox MAX-M10S GNSS + 10 MHz OCXO → iCE40UP5K FPGA. USB, Wi-Fi, and the web server never touch a timing edge. Outside GNSS-locked `RUN`, the LED array blanks automatically—StratumZero never shows a time word it cannot stand behind.
- **Optical + Electrical in One Frame:** SMA **INPUT** timestamps external 0–5 V camera strobes/triggers on the 100 ns hardware tick (~30 ns RMS single-edge; ~3 ns averaged) alongside GNSS time-marks. SMA **OUTPUT** fires 5 V pulses or pulse trains on exact UTC ticks.
- **Scriptable & Auditable:** Built-in Stratum 1 NTP, OLED (`clock` and 16× `stack` modes), JSON REST API, Server-Sent Events stream, rollback-safe OTA, and 100% open-source hardware, gateware, and firmware (MIT).

---

### Early Access vs. Pro Edition

We are releasing **exactly 50 serialized Early Access units (`SZ-A-0001` through `SZ-A-0050`) at \$3,000** before transitioning production to the **\$6,000 CNC Aluminum Pro Edition** with 2-year traceable calibration.

| Feature | Early Access (`SZ-A-EA`) | Pro Edition (`SZ-B-PRO`) |
|---|---|---|
| **Price** | **\$3,000** *(50% off Pro)* | **\$6,000** |
| **Allocation** | **50 serialized units** (`SZ-A-0001`–`SZ-A-0050`) | Ongoing production |
| **Enclosure** | Carbon-fiber nylon (PA-CF), laser-marked back plate, 1/4-20 tripod mount | CNC-machined 6061-T6 aluminum, bead-blasted black anodised, laser-marked |
| **Hardware Timebase** | Rev A: 10 MHz OCXO (100 ns tick), 15.26 µs optical LSB | Rev B: 80 MHz PLL (12.5 ns tick), shielded OCXO/Wi-Fi, holdover display |
| **Calibration & Docs** | Bench acceptance sheet, laser-etched `SERIAL`/`MAC`/`CAL DUE` | **2-year traceable calibration certificate** (as-found/as-left optical + electrical delays); biennial recalibration (`SZ-CAL-2Y`, \$950) |
| **Upgrade Path** | **\$1,500 trade-in / upgrade credit** toward a Pro Edition unit | — |
| **In the Box** | Hard transport case, active GNSS antenna, SMA test lead, USB-C PD cable, Quick-Start card | Same + signed Traceable Calibration Certificate |

---

### Procurement FAQ

- **Do you accept Purchase Orders / Net-30?** Yes. Corporate cards, ACH/wire transfer, and Net-30 POs for universities, national labs, and established companies.
- **My institution requires 3 quotes over \$2,500—can you help?** Yes. Download our ready-to-file **Sole-Source Justification PDF** and **1-Page Datasheet**; W-9 and formal quote PDFs are sent same-day.
- **Is the design open source?** Yes—MIT-licensed schematics, Verilog gateware, and Rust firmware live at `github.com/OrbitalCommons/stratumzero`, so your engineering team can audit the entire timing chain while buying tested, serialized, turnkey hardware.
- **What power and antenna do I need?** Any USB-C Power Delivery source offering 5 V at ≥ 1.5 A (standard phone/laptop PD supply) and a sky view for the included active SMA GNSS antenna. Warm-up takes 3 minutes.

---

## Part 2: Direct B2B Outbound Templates

Keep outbound messages under 100 words. Lead with the concrete timing problem they already have, attach the 1-page Datasheet PDF (or link the 20-second demo clip), and mention the 50-unit Early Access cap naturally.

### Template A — Robotics / AV / Humanoid Perception & Calibration Leads

> **Subject:** Measuring true glass-to-UTC camera latency (15 µs optical reference)
>
> Hi [Name] — saw your team’s work on [specific robot / perception stack / multi-cam rig].
>
> We built **StratumZero**, a GNSS-disciplined optical & electrical UTC clock (MAX-M10S + 10 MHz OCXO + iCE40 FPGA) that puts a 16-bit reflected-Gray LED time word (15.26 µs/step across 4 vertical rows) directly in your camera’s FOV, alongside 100 ns hardware-timestamped SMA trigger I/O and a REST API. Point a rig at it and you get absolute glass-to-timestamp latency, rolling-shutter readout rate, and camera-to-IMU/LiDAR offset in one capture.
>
> We’re releasing 50 serialized Early Access units at \$3,000 before moving to our \$6,000 CNC aluminum Pro line (with traceable calibration). Happy to send the 1-page datasheet or a 20-second decode clip if useful for your calibration bench.
>
> Best,
> Matt · OrbitalCommons

### Template B — Space Domain Awareness (SSA) / Astronomy / Ground-Station Teams

> **Subject:** Sub-millisecond optical UTC verification for [Org]’s tracking cameras
>
> Hi [Name] — we built **StratumZero** specifically for optical UTC exposure-midpoint calibration on tracking and scientific cameras.
>
> It disciplines an iCE40 FPGA to a u-blox MAX-M10S + 10 MHz OCXO and drives 4 rows of 16 LEDs in reflected Gray code (15.26 µs/step, 30–45 ns edge jitter, blanks automatically outside GNSS lock), plus SMA trigger-in/out hardware timestamping (~30 ns RMS single-edge, ~3 ns averaged) and Stratum 1 NTP. Everything mounts on a 1/4-20 tripod and ships with full open-source firmware/gateware so the timing budget is completely auditable.
>
> We’re offering a 50-unit Early Access batch at \$3,000 (with PO / sole-source docs ready) ahead of our \$6,000 CNC aluminum traceable-cal Pro line. Would the 1-page datasheet + uncertainty budget be helpful for your team?
>
> Best,
> Matt · OrbitalCommons

### Template C — Virtual Production (ICVFX) / Motion-Capture / High-Speed Vision

> **Subject:** Microsecond optical + trigger latency verification (beyond SMPTE slates)
>
> Hi [Name] — quick note in case your team validates camera-to-tracking, LED-wall genlock, or multi-camera sync latency.
>
> SMPTE timecode slates stop at frame/ms resolution, so we built **StratumZero**: a GNSS-disciplined FPGA reference with a 64-LED reflected-Gray array (15.26 µs optical steps across 4 vertical rows to capture rolling shutter in one frame) plus hardware-timestamped SMA trigger I/O and an HTTP API.
>
> We’re releasing 50 Early Access units at \$3,000 before launching the \$6,000 CNC aluminum Pro Edition with 2-year traceable calibration. Happy to send the 1-page spec sheet or run a quick demo clip if this fits your test bench.
>
> Best,
> Matt · OrbitalCommons
