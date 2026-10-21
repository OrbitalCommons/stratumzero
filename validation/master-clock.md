# Master clock selection: Time Machines reference for calibrator validation

Retrieved 2026-10-20 from timemachinescorp.com (product pages, the TM3000 manual
PDF and the "TimeMachines Time Server Accuracy" paper). Prices, stock status and
specifications are as published on that date. Items marked **(unverified)** are
not stated by the vendor and must be checked on receipt.

## Recommendation

> **Precision note (2026-10-20):** the TM3000A's PPS (±20 ns, single-band
> consumer receiver) is the same class as the board's MAX-M10S, so it cannot
> verify tens-of-ns claims. For time-of-day accuracy use a ZED-F9T dual-band
> timing receiver read by the TAPR TICC; keep the TM3000A for NTP/PTP and the
> 10 MHz reference. See [calibration-strategy.md](calibration-strategy.md) §3.

**Buy the Time Machines TM3000A GNSS NTP/PTP time server ($999.99, "In stock").**

It is the only current Time Machines model that offers all of the following:

- **1 PPS and synchronized 10 MHz outputs** (two SMB jacks, 3.3 V logic).
- **Multi-constellation GNSS** (GPS, GLONASS, Galileo, BeiDou), selectable.
- **PTP with hardware timestamping** on dual gigabit Ethernet, plus Stratum-1 NTP.
- An **OCXO (20 ppb)** for holdover.
- An **antenna cable delay setting** (in ps) that phase-aligns the 1PPS/10 MHz outputs.
- An LCD, a status web page and an antenna current monitor.

The closest alternative, the **TM2500C** ($799.99), has the same PPS + 10 MHz
outputs on SMB, but it is **GPS-only**, has 10/100 Ethernet, and is
**back-ordered ("Expected back in stock November")**. The beta boards arrive this
week, and the $200 difference is small next to a delay of a month or more.

### Accessories to order with it

| Item | Why | Source (retrieved 2026-10-20) | Price |
|---|---|---|---|
| TM3000A | Reference PPS, 10 MHz, NTP and PTP | https://timemachinescorp.com/product/tm3000/ | $999.99 |
| GNSS Outdoor Timing Antenna (Calian TW3742, 40 dB LNA, N-female, IP67) | Clear-sky timing antenna. The included patch antenna works at a window but degrades the PPS (see the manual's §2.2.6) | https://timemachinescorp.com/product/gnss-outdoor-timing-antenna/ | $169.99 |
| RG-58 cable, SMA-male / N-male | Antenna to splitter. Vendor quotes 1319 ps/ft (VF 0.77) for its LMR-195/RG-58 | https://timemachinescorp.com/product/sma-male-plug-to-type-n-male-plug-extension-cable-with-rg-58/ | varies by length |
| Lightning arrestor 0–7 GHz | Only if the antenna goes on a roof or mast | https://timemachinescorp.com/product/lightning-arrestor-0-6-ghz/ | $49.99 |
| GPS splitter 1×2: one port passes DC, the other is DC-blocked with a 200 Ω load. GPS Networking **LDCBS1X2**, SMA | Shared antenna for the DUT and the reference (secondary cross-check, below) | NavtechGPS https://www.navtechgps.com/?p=13320 ($285.00); SkyGeek SMA variant https://skygeek.com/gps-networking-ldcbs1x2-passive-antenna-splitter-sma.html ($377.03) | ~$285 |
| Budget splitter alternative: Mini-Circuits ZX10-2-20-S+ (200–2000 MHz) **plus** an inline DC block (Mini-Circuits BLK-89-S+, 0.1–8000 MHz, 50 V) on the DUT port | Cheaper if the LDCBS1X2 is unavailable. Its DC-pass behaviour is **unverified**, so the DC block on the DUT port is mandatory | ZX10-2-20-S+ $29.95 (search snippet); BLK-89-S+ https://www.minicircuits.com/pdfs/BLK-89-S+.pdf (price not retrieved) | ~$30 + DC block |
| 2–3 × SMB-to-BNC cables | **The TM3000A does not list SMB cables in the box** (the TM2500C includes 2). Check the SMB jack gender on receipt **(unverified)** | Any RF cable vendor | ~$15–40 each |
| Optional: TM2503B 10 MHz + 1PPS distribution amplifier | 3 isolated BNC 50 Ω outputs, 33 ns PPS delay, 10 MHz filtered to sine | https://timemachinescorp.com/product/tm2503-10mhz-distribution-amplifier/ | $299.99 |

The adapter doc recommends the small REF-DIST board (`adapter-boards.md`, A1) in
place of the TM2503B. The DUT trigger input wants a **5 V** edge, while the
TM2503B outputs "TTL into 50 Ω" at an amplitude the vendor does not state.

## Product survey (Time Machines, 2026-10-20)

| Model | Price / stock | GNSS | Oscillator | PPS out | 10 MHz out | NTP | PTP | Notes |
|---|---|---|---|---|---|---|---|---|
| TM1000A | $349.99, in stock ("availability impacted by AI center material demand") | GPS only | not stated | Yes, on the serial port; accuracy not specified | No | Stratum 1. Accuracy paper: ±1 ms raw on LAN, ~80 µs averaged | No | 2 W, 5 V. NMEA serial |
| TM2000B | $549.99, in stock | GPS only | OCXO 20 ppb | **No** | No | Stratum 1, >750 req/s; ≈ −20 µs vs reference (paper) | v2 HW timestamp, <1 µs, ±400 ns jitter | 10/100 Ethernet |
| TM2500C | $799.99, **back-ordered to November** | GPS only | OCXO 20 ppb | Yes, SMB | Yes, SMB, printed test report | as TM2000B | as TM2000B | Includes 2 SMB-BNC cables. ADEV plot published |
| **TM3000A** | **$999.99, in stock** | **GPS/GLONASS/Galileo/BeiDou (MediaTek MT3333)** | OCXO 20 ppb | **Yes, SMB, 3.3 V logic, 50 % duty, rising edge = second, "±20 ns"** | **Yes, SMB, 3.3 V logic, rising edge aligned to the PPS rising edge, "±20 ns correlation"** | Chrony, >1900 req/s, "better than 1 ms + network jitter" | v2 HW timestamping, dual GbE, "<500 ns" accuracy, "±200 ns" jitter; 802.1AS, G.8265.1/8275.1/8275.2 | 8–48 V DC, 8 W start / 6 W run. Antenna bias 5 V (jumper for 3.3 V). Antenna cable-delay setting in ps |
| TM2503B (accessory) | $299.99, in stock | – | – | Distributes 3 × PPS (TTL, 33 ns delay) | 3 × 10 MHz sine | – | – | 12 V. BNC 50 Ω |

Sources:
- TM1000A: https://timemachinescorp.com/product/gps-time-server-tm1000a/
- TM2000B: https://timemachinescorp.com/product/gps-ntpptp-network-time-server-tm2000/
- TM2500C: https://timemachinescorp.com/product/gps-ntpptp-network-time-server-10mz-output-tm2500/
- TM3000A: https://timemachinescorp.com/product/tm3000/
- TM3000 manual (spec §8 and connections §2.2): https://timemachinescorp.com/wp-content/uploads/TM3000Manual.pdf
- Accuracy paper (TM1000A/TM2000B/TM2500C vs Microsemi TimeProvider 2700): https://timemachinescorp.com/wp-content/uploads/TMTimeServerAccuracyRevB.pdf
- Allan deviation plot (TM2500, also linked from the TM3000A page): https://timemachinescorp.com/wp-content/uploads/TM2500AllanDev.pdf
- Accessories: https://timemachinescorp.com/product-category/time-server-accessories/

### Facts quoted from the TM3000 manual (verified, retrieved PDF)

- §2.2.6 PPS: "3.3V logic output driven by the DPLL hardware and derived from the
  1PPS output of the GNSS receiver through a DPLL. It is a 50% duty cycle output
  where the positive rising edge denotes the second boundary. The GNSS receiver
  1PPS output is specified at +/20 nano-seconds." It also warns that units
  configured for different constellations will be offset from each other.
- §2.2.7 10 MHz: 3.3 V logic, from the frequency-corrected OCXO, with its rising
  edge coincident with the PPS rising edge.
- §3.4.12 Antenna cable delay: entered in ps, 1319 ps/ft for the vendor's cable.
  It affects only the phase alignment of the 1PPS and 10 MHz outputs, not NTP/PTP.
- §8.2: MediaTek MT3333, "High accuracy 1-PPS, ±20ns jitter", cold TTFF typically 35 s.
- §8.4: for best holdover, the unit needs 8 h of operation after 24 h off, 24 h
  after 1 week off, and 48 h after 1 month off.
- §2.2.2: no battery backup of position, so every power-up is a cold start.

### Facts from the accuracy paper (TM2000B/TM2500C, same family; verified)

- In PTP mode it ran "within about 200 nano-seconds" of a TimeProvider 2700, with ±500 ns raw jitter.
- In NTP mode it ran about −20 µs vs the reference after a firmware improvement.
- In holdover it drifted about 34 µs in 19 h, which the paper extrapolates to
  ~43 µs/day, 1.3 ms/30 days and 16 ms/year. The paper notes this depends on the
  correction quality at the moment GNSS is lost.

### Unverified for the TM3000A (check on receipt)

- PPS and 10 MHz output impedance and drive into 50 Ω, and the SMB jack gender.
- A numeric holdover specification. The manual gives none; assume the TM2000B
  figures (~43 µs/day) until measured.
- Whether the 10 MHz is usable directly as a TAPR TICC reference, which expects
  nominally +3 dBm sine but "operates over a wide amplitude range". Start with a
  6 dB SMA/BNC attenuator and look at the TICC reference input on the scope.
- PTP accuracy with our Intel I210 client. The vendor figure (<500 ns) uses its own test setup.

## What "reference" means here, and what it does not

The DUT's optical word has a 15.2588 µs LSB, and the timestamp paths have
12.5–100 ns ticks. The validation targets are therefore microsecond to
sub-microsecond. The TM3000A PPS (±20 ns class) is 1–2 orders of magnitude better
than that, which is sufficient. It is not a traceable national-lab reference: it is
another GNSS receiver, of similar class to the DUT's MAX-M10S (30 ns RMS / 60 ns
99 % time pulse, per the u-blox MAX-M10S datasheet UBX-20035208). The
reference's value comes from four things:

1. **Independent hardware.** It uses a different vendor's receiver (MediaTek vs
   u-blox), a different antenna path when not split, and a separate
   timing-correction pipeline. Errors common to both are limited to the sky and,
   when shared, the antenna.
2. **A 10 MHz phase-coherent with its PPS.** This disciplines the TICC and the
   scope timebase, measures the DUT OCXO frequency, and lets a reference
   word display (adapter A3) run at the same rate.
3. **Holdover that is better than the DUT's** (the TM2000B family figure is
   ~43 µs/day). Two caveats follow. During DUT holdover tests the reference keeps
   GNSS lock, so its holdover does not matter there. During reference outages,
   tests must stop.
4. **PTP to a hardware-timestamping PC NIC.** This puts the analysis PC's clock
   within ~1 µs of the reference, which is required for the NTP-server test and for
   host-side latency measurements of external devices.

```mermaid
flowchart LR
    ANT["Outdoor GNSS timing antenna<br/>Calian TW3742, 40 dB, N"] -->|"RG-58, known length"| SPL["1x2 splitter<br/>J1 DC-pass / J2 DC-blocked + 200 Ω"]
    SPL -->|"J1: DC from TM3000A 5 V"| TM["TM3000A<br/>MT3333 + OCXO + DPLL"]
    SPL -->|"J2: DC-blocked"| DUT["DUT J5 (MAX-M10S)<br/>VCC_RF sees an open"]
    TM -->|"1PPS 3.3 V SMB"| DIST["REF-DIST adapter (A1)<br/>5 V PPS fan-out + 10 MHz buffer"]
    TM -->|"10 MHz 3.3 V SMB"| DIST
    DIST -->|"PPS 5 V"| J6["DUT trigger IN J6"]
    DIST -->|"PPS"| TICC["TAPR TICC ch A"]
    DIST -->|"10 MHz"| TICCREF["TICC ref / scope ext ref"]
    DIST -->|"PPS"| SCOPE["Scope ch1 trigger"]
    TM -->|"PTP, GbE direct cable"| PC["Analysis PC<br/>Intel I210 PHC + phc2sys"]
    TM -->|"NTP"| PC
    DUT -.->|"Wi-Fi: HTTP API, SSE, NTP"| PC
```

## How the reference is used

| Role | Signal path | Used in tests |
|---|---|---|
| UTC second boundary (primary) | TM3000A PPS → A1 → scope ch1 / TICC chA | All timing tests: DUT PPS (TP13), display all-off edge (photodiode), trigger-out (J7) |
| Known-time stimulus | TM3000A PPS → A1 5 V → DUT J6 | Trigger-in timestamp accuracy; TIM-TM2 cross-check |
| Frequency reference | TM3000A 10 MHz → A1 → TICC ref, scope 10 MHz ref in | OCXO frequency, warm-up and holdover; TICC timebase |
| Time-of-day for hosts | TM3000A PTP → I210 PHC → system clock (phc2sys) | NTP-server accuracy; host timestamps of external devices; camera host latency |
| Reference NTP | TM3000A NTP (LAN) | Side-by-side NTP comparison with the DUT NTP server |
| Reference optical clock | TM3000A 10 MHz + PPS → A3 reference word display, or a "golden" DUT slaved to reference PPS | Webcam differential method (`webcam-method.md` §6.1) |

## Secondary cross-check: DUT GNSS vs reference GNSS on a shared antenna

Purpose: separate the DUT receiver's PPS error from antenna, sky and multipath
effects, and check the DUT's `CFG-TP-ANT_CABLEDELAY` and `USER_DELAY` handling.

Setup:

- One antenna feeds both units through the splitter.
- The reference's antenna-delay setting is the cable length from the antenna to
  the splitter plus the splitter to the TM3000A, at 1319 ps/ft.
- The DUT's `CFG-TP-ANT_CABLEDELAY` is the same antenna-to-splitter length plus
  its own splitter-to-J5 length. Use velocity factors from the actual cable
  datasheets.
- Configure both receivers for the **same constellation set**, GPS-only first.
  The TM3000 manual warns that different constellation sets produce offsets
  between units.

Measurement:

- Run the TICC in timestamp mode with its 10 MHz reference from the TM3000A.
- Connect chA to the reference PPS (from A1) and chB to DUT **TP13 PPS_SRC**,
  using a ×10 probe tip or a short coax pigtail to the SMA shell ground.
- Log at least 24 h. Separately log the DUT's TIM-TP `qErr` through
  `/api/gps` (or the raw UBX log).

Analysis:

- Compute `d(t) = t_DUT_PPS − t_REF_PPS`, with and without the DUT qErr correction.
  Report the mean, RMS, 99th percentile and TDEV.
- **Expected (assumption):** |mean| < 50 ns after cable-delay correction, and
  RMS ≲ 30 ns raw, falling with qErr correction.
- **Pass:** |mean| < 100 ns and 99th percentile < 150 ns over 24 h. These are
  provisional limits sized against the 30 ns/60 ns M10S spec plus ±20 ns for the
  reference.

Then repeat with **separate antennas**: the DUT on its own active antenna (≤ 50 mA,
tolerant of ~3.3 V minus the 10 Ω drop) and the reference on the outdoor
antenna. This shows the realistic installed error.

Safety notes (from `fab/STATUS.md` and `docs/power-control.md`):

- The DUT antenna bias (U6 VCC_RF through R5 10 Ω) is **not current-limited**. A
  shorted antenna burns R5.
- Never connect the DUT to a splitter port that passes DC towards a port powered
  by the TM3000A's 5 V antenna feed. Always put the DUT on the DC-blocked port.
- With the DUT's port DC-blocked, its antenna bias sees an open. That is harmless:
  this receiver has no antenna supervisor fitted.
- The splitter costs about 3.5 dB. With a 40 dB antenna LNA the M10S should stay
  in its default low-gain LNA mode. Confirm C/N0 in NAV-SAT and the AGC/jamming
  indicators in MON-RF. If C/N0 is above ~50 dB-Hz with front-end compression
  signs, add a 6–10 dB pad on the DUT port.

## Ordering checklist

1. TM3000A, the GNSS outdoor timing antenna, the SMA-N RG-58 cable at the length
   needed, and the lightning arrestor if outdoors.
2. LDCBS1X2-SMA splitter (or ZX10-2-20-S+ plus BLK-89-S+).
3. SMB-BNC cables ×3; BNC-SMA adapters; one SMA 6 dB attenuator.
4. Intel I210-T1 for the analysis PC, with a direct Cat6 cable to the TM3000A
   (see `test-plan.md` §9).

No purchases have been made by this plan.
