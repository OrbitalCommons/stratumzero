# Certificate of Calibration — StratumZero

<div class="header-bar">
  <div class="brand">
    <svg class="mark" viewBox="5 3 22 58" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
      <path d="M16 3C16 10.15 19.85 14 27 14C19.85 14 16 17.85 16 25C16 17.85 12.15 14 5 14C12.15 14 16 10.15 16 3Z"/>
      <path d="M16 27.5C16 33.025 18.975 36 24.5 36C18.975 36 16 38.975 16 44.5C16 38.975 13.025 36 7.5 36C13.025 36 16 33.025 16 27.5Z"/>
      <path d="M16 47C16 51.55 18.45 54 23 54C18.45 54 16 56.45 16 61C16 56.45 13.55 54 9 54C13.55 54 16 51.55 16 47Z"/>
    </svg>
    <div>
      <div class="org">OrbitalCommons Metrology · Sample Template (Pro Edition &amp; Recalibration Service)</div>
      <div class="title">Certificate of Calibration</div>
      <div class="tagline">StratumZero GNSS-Disciplined Optical &amp; Electrical UTC Time Reference</div>
    </div>
  </div>
  <div class="badge-box">
    <div class="badge-label">SAMPLE CERT</div>
    <div class="badge-meta">Cert #: SZ-CAL-YYYY-NNNN</div>
  </div>
</div>

### 1. Unit Under Test (Matches Laser-Marked Back Plate)

| Back-Plate Field | Recorded Value | Hardware &amp; Software Record | Recorded Value |
|---|---|---|---|
| **SERIAL** | `SZ-B-0001` *(sample)* | **Model / SKU** | StratumZero Pro (`SZ-B-PRO`) |
| **MAC (Station)** | `E8:3D:C1:XX:XX:XX` | **Hardware Revision** | `[Rev B Carrier / Affogato v1]` |
| **MADE** | `YYYY-MM` | **Firmware / FPGA** | `[vX.Y.Z+sha / FPGA vX.Y]` |
| **CAL DUE** | `YYYY-MM-DD` *(+24 months)* | **Calibration Date** | `YYYY-MM-DD` |
| **WI-FI (Default AP)** | `StratumZero-XXXXXX` | **Procedure** | `SZ-MET-001 Rev 1.0` |

### 2. Traceability &amp; Reference Standards

Measurements reported on this certificate are traceable to **UTC(NIST) / UTC(USNO)** via calibrated laboratory time-interval and frequency standards maintained under ISO/IEC 17025 accredited calibration intervals:

| Lab Reference Asset | Model / Description | Asset ID | Calibrated By / Report # | Cal Due |
|---|---|---|---|---|
| **Primary Time/Freq Ref** | `[e.g. GNSS-disciplined Rubidium / Cesium 10 MHz & 1 PPS]` | `[REF-01]` | `[Accredited Lab / Cert #]` | `[YYYY-MM-DD]` |
| **Time Interval Counter** | `[e.g. Keysight 53230A / Pendulum CNT-91, ≤ 20 ps res]` | `[TIC-01]` | `[Accredited Lab / Cert #]` | `[YYYY-MM-DD]` |
| **Optical Photodiode Probe** | `[e.g. Thorlabs DET10A2 / PDA10A2, ≤ 10 ns rise time]` | `[OPT-01]` | `[Fixture delay characterized]` | `[YYYY-MM-DD]` |

**Environmental Conditions:** Ambient Temperature `[22.0 ± 1.5 °C]` · Relative Humidity `[45 ± 10 %RH]` · Thermal Soak `≥ 30 min` (after 3-min OCXO warm-up) · Coverage Factor **`k = 2` (~95% confidence)**.

### 3. Calibration Results (As-Found / As-Left)

| Test Parameter | Test Condition | Spec / Limit | As-Found | As-Left | Unc. (k=2) | Result |
|---|---|---|---|---|---|---|
| **OCXO Freq Offset** | Disciplined 10 MHz vs. Ref (100 s) | `±500 ppb` | `[+XX.X ppb]` | `[+XX.X ppb]` | `±0.5 ppb` | `[PASS]` |
| **GNSS 1 PPS Offset** | 100-pulse mean, cable delay applied | `±100 ns` | `[+XX.X ns]` | `[+XX.X ns]` | `±12 ns` | `[PASS]` |
| **1 PPS Jitter (1σ)** | 100 consecutive intervals | `≤ 40 ns RMS` | `[XX.X ns]` | `[XX.X ns]` | `±2 ns` | `[PASS]` |
| **Trigger-In Timestamp** | 100× 5 V Ref PPS into `INPUT` (J6) | Mean &amp; σ logged | `+[XXX] / σ [XX] ns` | `+[XXX] / σ [XX] ns` | `±15 ns` | `[PASS]` |
| **Trigger-In RC Delay** | Rising-edge offset (2.5 V threshold) | ~700 ns nominal | `[XXX ns]` | `[XXX ns]` | `±15 ns` | `[INFO]` |
| **Trigger-Out Accuracy** | Scheduled 1 Hz pulse on `OUTPUT` (J7) | `±150 ns` (A) / `±50 ns` (Pro) | `[+XX.X ns]` | `[+XX.X ns]` | `±15 ns` | `[PASS]` |
| **Optical LED Delay** | Photodiode on Bit 15 (`0x8000`) vs. PPS | Fixed optical offset | `[+XXX ns]` | `[+XXX ns]` | `±25 ns` | `[INFO]` |
| **Optical Array Check** | All 64 LEDs (binary, Gray, walk) | 64/64 functional | `64 / 64` | `64 / 64` | — | `[PASS]` |
| **Holdover Drift (1 hr)** | GNSS disconnected after 30 min lock | `±5.0 µs` (Pro) | `[±X.XX µs]` | `[±X.XX µs]` | `±0.05 µs` | `[PASS]` |
| **Power &amp; Fault Safety** | USB-C PD 5 V ≥ 1.5 A, rail sequencing | Clean `RUN`, 0 faults | `Nominal` | `Nominal` | — | `[PASS]` |

<div class="callout">
<strong>Using characterized offsets:</strong> For absolute sub-microsecond camera or strobe calibration, subtract the unit-specific <strong>Optical LED Delay</strong> and <strong>Trigger-In RC Delay</strong> above (plus GNSS coax propagation delay, ~5 ns/m for RG-316/RG-58).
</div>

### 4. Certification &amp; Recalibration Interval

OrbitalCommons certifies that the unit above was calibrated per `SZ-MET-001` and met all published specifications at test. Recommended recalibration interval is **24 months**, matching the laser-engraved `CAL DUE` date on the back plate (`SKU: SZ-CAL-2Y`).

<div class="sig-row">
  <div><strong>Calibration Engineer:</strong> ______________________________ &nbsp;&nbsp; <strong>Date:</strong> ____________</div>
  <div><strong>Quality Approval:</strong> __________________________________ &nbsp;&nbsp; <strong>Date:</strong> ____________</div>
</div>
