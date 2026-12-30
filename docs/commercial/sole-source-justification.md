# Sole-Source Justification — StratumZero Optical & Electrical UTC Time Reference

<div class="header-bar">
  <div class="brand">
    <svg class="mark" viewBox="5 3 22 58" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">
      <path d="M16 3C16 10.15 19.85 14 27 14C19.85 14 16 17.85 16 25C16 17.85 12.15 14 5 14C12.15 14 16 10.15 16 3Z"/>
      <path d="M16 27.5C16 33.025 18.975 36 24.5 36C18.975 36 16 38.975 16 44.5C16 38.975 13.025 36 7.5 36C13.025 36 16 33.025 16 27.5Z"/>
      <path d="M16 47C16 51.55 18.45 54 23 54C18.45 54 16 56.45 16 61C16 56.45 13.55 54 9 54C13.55 54 16 51.55 16 47Z"/>
    </svg>
    <div>
      <div class="org">Procurement Support Document · Ready-to-File Template</div>
      <div class="title">Sole-Source Justification</div>
      <div class="tagline">StratumZero GNSS-Disciplined Optical &amp; Electrical Time Reference (OrbitalCommons)</div>
    </div>
  </div>
  <div class="badge-box">
    <div class="badge-label">PROCUREMENT</div>
    <div class="badge-meta">SKUs: SZ-A-EA / SZ-B-PRO</div>
  </div>
</div>

| Field | Buyer Entry | Field | Buyer Entry |
|---|---|---|---|
| **Requisition / Grant #** | `[Insert Requisition / Award #]` | **Vendor** | OrbitalCommons |
| **Requesting PI / Lead** | `[Insert Name, Title, Dept]` | **SKU / Edition** | `[SZ-A-EA ($3,000) / SZ-B-PRO ($6,000)]` |
| **Quantity &amp; Total** | `[Qty] × [$3,000 / $6,000] = [$Total]` | **Date** | `[YYYY-MM-DD]` |

### 1. Description of Required Instrumentation

Our team requires a portable, GNSS-disciplined optical and electrical UTC timing reference capable of calibrating absolute camera glass-to-timestamp latency, rolling-shutter readout skew, multi-camera synchronization offset, and camera-to-sensor (IMU/LiDAR/strobe) timing alignment directly against UTC in both laboratory and field environments.

### 2. Unique Technical Capabilities (Why Only StratumZero Meets the Requirement)

**StratumZero** (designed and manufactured by **OrbitalCommons**) is the only commercially available turnkey instrument that combines all of the following capabilities in a single tripod-mountable unit:

1. **Sub-millisecond optical UTC readout in reflected Gray code:** A 64-LED front-panel array organized as four identical vertical rows of 16 bits displaying `floor(65536 × fraction of UTC second)` at **15.26 µs per step** (30–45 ns edge jitter, hardware-driven by an iCE40UP5K FPGA disciplined to a u-blox MAX-M10S GNSS receiver and 10 MHz OCXO). Reflected Gray-code mode guarantees that only one LED column transitions per step, enabling unambiguous decoding even when camera exposures straddle a bit transition, while the four vertically spaced rows simultaneously measure rolling-shutter scan rate in a single image.
2. **Unified optical + electrical hardware timebase:** The same FPGA timebase (100 ns tick on Rev A; 12.5 ns planned on Pro) provides an SMA trigger input (hardware-timestamped at ~30 ns RMS single-edge and independently captured by the GNSS receiver time-mark engine) and an SMA trigger output scheduled to fire on exact UTC ticks—allowing direct optical-to-electrical cross-verification without external synchronization glue.
3. **Fail-safe timing integrity &amp; automated API:** Outside GNSS-locked `RUN` state, the optical display blanks automatically so an uncalibrated time word is never presented to a camera. A built-in Stratum 1 NTP server, JSON REST API, Server-Sent Events stream, and calibration session logger enable scripted automated bench testing.
4. **Open, auditable architecture (MIT):** Full schematic, gateware, and firmware auditability allows our engineering team to verify the complete timing path and uncertainty budget—critical for scientific reproducibility and safety-critical perception validation.

### 3. Market Research &amp; Why Commercial Alternatives Are Not Equivalent

| Alternative Category | Representative Products | Why Not Equivalent |
|---|---|---|
| **Cinema / Broadcast Timecode Slates** | Denecke TS-C, Ambient Lockit Slate (\$1,400–\$2,500) | Display SMPTE frame-rate / millisecond digits only (~10–40 ms visual resolution). No microsecond binary/Gray-code optical array, no multi-row rolling-shutter geometry, no hardware-timestamped SMA trigger FIFO, and no native GNSS UTC lock with REST telemetry. |
| **Electrical GNSS / PTP Grandmasters** | Meinberg, Safran/Orolia, Microchip (\$3,000–\$15,000+) | Provide electrical 1 PPS, 10 MHz, and PTP/NTP only; have **no calibrated optical output** and therefore cannot measure optical-to-digital camera pipeline latency, ISP delay, or rolling shutter without building custom external hardware. |
| **In-House Custom Build** | Custom FPGA + GNSS + OCXO + LED PCB + enclosure | Replicating StratumZero’s PCB, FPGA gateware, firmware, enclosure, and bench verification requires an estimated **3–6 engineering weeks (\$15,000–\$30,000+ loaded cost)** plus parts lead time, far exceeding the \$3,000 Early Access / \$6,000 Pro unit cost while introducing unverified timing bugs. |

### 4. Price Reasonableness &amp; Certification

Purchasing StratumZero directly from its sole manufacturer, **OrbitalCommons**, at **\$3,000** (`SZ-A-EA`, limited 50-unit Early Access batch) or **\$6,000** (`SZ-B-PRO`, CNC aluminum enclosure with 2-year traceable calibration certificate) is materially less expensive than both in-house engineering development and commercial electrical-only timing instruments, and is the only practical means of achieving sub-100 µs optical UTC camera calibration on schedule.

<div class="sig-row">
  <div><strong>Prepared by:</strong> ____________________________________ &nbsp;&nbsp; <strong>Date:</strong> ____________</div>
  <div><strong>Approved by:</strong> ____________________________________ &nbsp;&nbsp; <strong>Date:</strong> ____________</div>
</div>
