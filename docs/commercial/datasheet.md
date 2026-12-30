# StratumZero

<div class="header-bar">
  <div class="brand">
    <svg class="mark" viewBox="5 3 22 58" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
      <path d="M16 3C16 10.15 19.85 14 27 14C19.85 14 16 17.85 16 25C16 17.85 12.15 14 5 14C12.15 14 16 10.15 16 3Z"/>
      <path d="M16 27.5C16 33.025 18.975 36 24.5 36C18.975 36 16 38.975 16 44.5C16 38.975 13.025 36 7.5 36C13.025 36 16 33.025 16 27.5Z"/>
      <path d="M16 47C16 51.55 18.45 54 23 54C18.45 54 16 56.45 16 61C16 56.45 13.55 54 9 54C13.55 54 16 51.55 16 47Z"/>
    </svg>
    <div>
      <div class="org">OrbitalCommons · Precision Timing Instrumentation</div>
      <div class="title">StratumZero</div>
      <div class="tagline">GNSS-Disciplined Optical &amp; Electrical UTC Time Reference — <em>The clock your camera can’t argue with.</em></div>
    </div>
  </div>
  <div class="badge-box">
    <div class="badge-label">DATASHEET</div>
    <div class="badge-meta">Rev A Early Access / Pro</div>
  </div>
</div>

StratumZero places a GNSS-disciplined, FPGA-driven UTC reference directly in your camera’s field of view while providing hardware-timestamped electrical trigger I/O, Stratum 1 NTP, and a REST/SSE control API. Built around a u-blox MAX-M10S GNSS receiver, a 10 MHz OCXO, and an iCE40UP5K FPGA, the FPGA alone touches every optical and electrical timing edge—USB, Wi-Fi, and the web server never sit in the timing path.

<div class="two-col">
<div>

### What It Measures

- **Glass-to-timestamp latency:** Absolute offset between real UTC photon arrival and host image/ROS/PTP timestamps.
- **Rolling-shutter readout:** Four identical vertical LED rows span 36 mm of frame height to measure per-line readout skew in a single frame.
- **Multi-camera &amp; sensor-fusion sync:** Simultaneous optical verification across camera rigs, IMUs, LiDARs, and LED walls.
- **Electrical trigger characterization:** Hardware timestamping of external camera strobes/shutters and UTC-scheduled pulse trains.

### Technical Specifications (Rev A as Built)

| Parameter | Specification |
|---|---|
| **Timebase** | u-blox MAX-M10S GNSS + 10 MHz OCXO → iCE40UP5K FPGA (100 ns hardware tick; 3 min OCXO warm-up) |
| **Optical Time Word** | 64 front-panel LEDs (4 identical rows × 16 bits) showing `floor(65536 × frac(UTC))`, **15.26 µs LSB** |
| **Optical Encoding** | Selectable **binary** or **reflected Gray code** (1 column switches per 15.26 µs step for straddle-safe decoding); adjustable LED VDD (2.89–4.67 V) |
| **Status OLED** | Human-readable `hh:mm:ss` UTC (`clock` mode with rotating telemetry, or 16× `stack` mode; blankable for optical runs) |
| **Trigger In (SMA)** | 0–5 V logic (2.5 V threshold, ~0.7 µs RC filter); hardware FPGA timestamp + independent GNSS time-mark capture (512-record FIFO) |
| **Trigger Out (SMA)** | 5 V high-impedance pulse or pulse train scheduled on an exact UTC tick via API |
| **GNSS Antenna (SMA)** | Active antenna port, 3.3 V bias (50 mA max); ML1220 rechargeable backup cell (~3-week almanac/clock retention) |
| **Network &amp; API** | 2.4 GHz Wi-Fi (STA up to 4 saved SSIDs / fallback AP), Stratum 1 NTP (UDP 123), web UI, JSON HTTP API &amp; SSE stream, dual-slot rollback-safe OTA |
| **Power** | USB-C Power Delivery, 5 V @ ≥ 1.5 A (never requests > 5 V; hardware rail sequencing &amp; over-current fault protection) |
| **Enclosure &amp; Mount** | 187.1 × 111.2 × 16.6 mm, laser-marked back plate (`SERIAL`, `MAC`, `MADE`, `CAL DUE`, QR manual), blind **1/4-20 tripod insert** in base |

</div>
<div>

### Accuracy &amp; Uncertainty Budget (Rev A)

| Quantity | Typical Performance | Limiting Factor |
|---|---|---|
| GNSS 1 PPS input | 30 ns RMS | MAX-M10S receiver |
| Hardware tick | 100 ns | 10 MHz OCXO (Rev A) |
| Trigger-in edge (single) | ≈ 30 ns RMS | Tick quantisation |
| Trigger-in edge (100× avg) | ≈ 3 ns | GNSS bias |
| Trigger-out start | Exact 100 ns tick | FPGA scheduler |
| LED bit transition | ≈ 30–45 ns + fixed LED delay | Tick + PPS jitter |
| Camera optical decode | ≈ 0.6–5 µs / row / frame | Exposure &amp; SNR |
| NTP over Wi-Fi | ≈ 0.1–1 ms | Wi-Fi jitter |
| Holdover (1 hr, no GNSS) | ≈ 0.3–4 µs (display blanks outside `RUN`) | OCXO temp drift |

<div class="callout">
<strong>Transparency note (Rev A):</strong> LED turn-on delay, ~0.7 µs trigger-in RC filter delay, receiver pulse quantisation error (logged, not applied), and antenna cable delay beyond receiver config are uncompensated in Rev A firmware; include them in absolute sub-microsecond budgets. Outside GNSS-locked <code>RUN</code>, the LED array blanks automatically—StratumZero never displays an unverified time word.
</div>

### Product Lineup &amp; Ordering

| SKU | Configuration | Unit Price |
|---|---|---|
| **`SZ-A-EA`** | **Early Access (Rev A)** — Limited to **50 serialized units** (`SZ-A-0001`–`SZ-A-0050`). Laser-marked PA-CF enclosure, bench acceptance report, eligible for upgrade credit toward Pro. | **\$3,000** |
| **`SZ-B-PRO`** | **Pro Edition (CNC Aluminum)** — Bead-blasted black-anodised 6061-T6 aluminum case, Rev B hardware (80 MHz PLL timebase, shielded OCXO/Wi-Fi, holdover), **2-year traceable calibration certificate**. | **\$6,000** |
| **`SZ-CAL-2Y`** | **Biennial Traceable Recalibration** — As-found / as-left timing, trigger, and photodiode optical delay report; updated `CAL DUE` record. | **\$950** |

**Included in the box:** Hard transport case with custom foam, serialized StratumZero unit, active GNSS antenna, SMA test lead, USB-C PD power cable, printed acceptance/calibration sheet, and Quick-Start card. Open-source hardware, firmware, and gateware (MIT): `github.com/OrbitalCommons/stratumzero`.

**Procurement:** Purchase Orders (Net-30), wire transfer, and corporate credit card accepted. W-9, formal quote PDF, and Sole-Source Justification available on request.

</div>
</div>

<div class="footer-strip">
  <span><strong>OrbitalCommons</strong> · StratumZero Timing Instrumentation</span>
  <span>Manual &amp; Open Docs: <code>orbitalcommons.github.io/projects/stratumzero/manual/</code></span>
  <span><code>github.com/OrbitalCommons/stratumzero</code></span>
</div>
