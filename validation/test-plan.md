# Beta bring-up, validation and acceptance test plan

Scope: the beta GPS time calibrator boards (JLCPCB order of 2026-10-14, see
`boards/gps-time-calibrator/fab/STATUS.md`) with module v1 (ESP32-S2FH4 +
iCE40UP5K), Y1 AOC97FAJC-10.0000, the OLED, the ML1220 in BT1, and the
3D-printed case.

This plan follows these sources: the bring-up state machine in
`docs/integration/README.md`, the cautions in `fab/STATUS.md`, power policy in
`docs/power-control.md`, probe access in `docs/testpoints.md`, and the register
contract in `docs/fpga-spi-abi.md`.

Every limit marked *provisional* is a starting threshold for beta. Revise it from
the beta data before production. "Expected" values are calculated from the
design docs unless marked as measured.

Related: [master clock](master-clock.md) · [webcam method](webcam-method.md) · [adapter boards](adapter-boards.md)

---

## 0. Order of operations

```mermaid
flowchart TD
    S0["S0 Incoming inspection<br/>(unpowered)"] --> S1["S1 Current-limited first power<br/>module only, switched rails off"]
    S1 --> S2["S2 USB-PD contract<br/>HUSB238 read-only"]
    S2 --> S3["S3 FPGA load + SPI ABI self-test<br/>(switched power OFF)"]
    S3 --> S4["S4 LOAD_ON: eFuse ramp, +3V3_LOGIC,<br/>I_MON calibration"]
    S4 --> S5["S5 LED_VDD / DAC sweep, OLED"]
    S5 --> S6["S6 GPS_ON: rails, UART, config,<br/>antenna, PPS"]
    S6 --> S7["S7 OCXO_ON: warm-up current,<br/>temperature, 10 MHz"]
    S7 --> S8["S8 Display walk, /OE, optical edges"]
    S8 --> S9["S9 Trigger IN"]
    S9 --> S10["S10 Trigger OUT + loopback"]
    S10 --> S11["S11 Timing accuracy vs reference<br/>(PPS, display, in, out)"]
    S11 --> S12["S12 Wi-Fi, HTTP API, NTP"]
    S12 --> S13["S13 Environmental, holdover, soak"]
    S13 --> S14["S14 Fault injection + acceptance summary"]
    S11 -.-> CAM["Webcam method validation<br/>(webcam-method.md §8)"]
```

Gates:

- Do not proceed past S1 with any rail out of tolerance or any unexplained
  current above 50 mA.
- Do not proceed past S4 without a verified I_MON calibration.
- Do not proceed past S7 until U15 temperature is measured at warm ambient.
- One board ("B1") goes through first. The others follow, one stage behind,
  after B1 clears each gate.

Recommended sequencing with the firmware still in progress:

- S0–S2 need only multimeter/scope work plus the module's existing firmware.
- S3 onward needs the bring-up firmware (the console commands in the
  integration README) and a gateware build implementing ABI 1.0.
- S11 onward needs the HTTP API.

---

## 1. Bench bill of materials

Prices were retrieved 2026-10-20 where a link is given. All other prices are
approximate and **unverified**. Nothing has been purchased.

### 1.1 Reference and timing

| # | Item | Purpose | Link | Approx. price |
|---|---|---|---|---|
| 1 | Time Machines **TM3000A** | Reference PPS, 10 MHz, NTP, PTP | https://timemachinescorp.com/product/tm3000/ | $999.99 |
| 2 | GNSS outdoor timing antenna (Calian TW3742, N-female) | Reference/shared antenna | https://timemachinescorp.com/product/gnss-outdoor-timing-antenna/ | $169.99 |
| 3 | RG-58 SMA-m/N-m cable, length to suit | Antenna feed | https://timemachinescorp.com/product/sma-male-plug-to-type-n-male-plug-extension-cable-with-rg-58/ | varies |
| 4 | GPS Networking LDCBS1X2 (SMA) splitter | Shared antenna; DUT on the DC-blocked port | https://www.navtechgps.com/?p=13320 | $285 |
| 5 | TAPR **TICC** timestamping counter (2 ch, <60 ps, 1 MΩ inputs, trigger ~1.7 V, safe to 5 V) | PPS/trigger/holdover logging | https://tapr.org/product/tapr-ticc/ | $249 (85 in stock) |
| 6 | Oscilloscope, ≥ 70 MHz, 4 ch, ideally with 10 MHz ref in. E.g. Siglent SDS804X HD (12-bit, 2 GSa/s) | Edges, ramps, delays | https://shop-us.siglent.com/?p=2831 | ~$438 |
| 7 | Thorlabs DET36A2 biased Si photodetector (DET36A ≤ 14 ns rise) | Optical edges (display ground truth) | https://www.thorlabs.com/ | ~$112–150 |
| 8 | SMB-BNC cables ×3; BNC-SMA adapters ×6; BNC tees ×4; SMA-SMA RG316 0.3 m ×3 (loopback); SMA 6 dB attenuator ×2; RG-58 BNC cables 1 m ×4 (measure each delay) | Interconnect | any RF vendor | ~$150 total |

### 1.2 Power and probing

| # | Item | Purpose | Link | Approx. price |
|---|---|---|---|---|
| 9 | USB-PD charger whose label lists a **5 V / 3 A** PDO (most ≥ 30 W PD chargers) | Normal DUT supply | – | ~$25 |
| 10 | Second charger offering only 5 V / 1.5 A or a non-PD 5 V port | Reduced-contract tests | – | ~$10 |
| 11 | ChargerLAB POWER-Z **KM003C** USB-C tester (VBUS V/I logging, PD analysis) | Inline VBUS current, PD contract | https://www.bestbuy.com/product/chargerlab-power-z-km003c-portable-usb-c-fast-charging-tester-pd3-1-qc5-0-digital-voltmeter-ammeter-power-bank-tester-black/CZWLLZRQ7L/sku/10191320 | ~$83 |
| 12 | Bench supply 0–6 V / ≥ 3 A with current limit and logging | Current-limited first power (via adapter A4) | – | ~$150–400 |
| 13 | Handheld DMM (≥ 4½ digits preferred) | Rails, shorts, I_MON calibration | – | – |
| 14 | Sensepeek **PCBite** kit with 4 × SP10 probes | Hands-free probing of the 1 mm bare test pads | https://www.tequipment.net/PCBite/series_pcbite-kit/ | ~$129 |
| 15 | 3.3 V USB-UART adapter (FTDI or CP2102), RX only | Sniff GPS UART at TP25 (and TP26) | – | ~$15 |
| 16 | K-type thermocouple + meter (≥ 2 channels), Kapton tape; optional thermal camera | U15/Y1/U17 temperatures | – | ~$40 (+$250 camera) |
| 17 | Insulated box (EPS) + 25–50 W heater + thermostat, or a small incubator | Warm-ambient tests (35–40 °C) | – | ~$60 |

### 1.3 Network and cameras

| # | Item | Purpose | Link | Approx. price |
|---|---|---|---|---|
| 18 | Linux PC with a PCIe slot + Intel **I210-T1** NIC (IEEE 1588 hardware timestamping) | PTP client of the TM3000A; analysis host | https://www.shi.com/product/29624404/Intel-I210-T1-Network-adapter | ~$94 |
| 19 | Dedicated 2.4 GHz Wi-Fi AP / router (ESP32-S2 is 2.4 GHz only) | Controlled Wi-Fi path for the API and NTP | – | ~$40 |
| 20 | Arducam **B0332** OV9281 global-shutter mono UVC camera ×2 | Webcam method instrument | https://www.welectron.com/Arducam-B0332-120fps-Global-Shutter-USB-Camera-Board | ~€57 each |
| 21 | Raspberry Pi 5 + Raspberry Pi Global Shutter Camera (IMX296) + 6–16 mm C/CS lens | Hardware-triggered reference camera | https://www.raspberrypi.com/documentation/accessories/camera.html | ~$150 |
| 22 | Optional: Blackfly S BFS-U3-04S2M-C | Strobe-output camera (best absolute) | https://www.edmundoptics.com/p/bfs-u3-04s2m-c-usb-31-blackflyr-s-monochrome-camera/49867/ | ~$361+ |
| 23 | Rigid camera mount, tripod for the DUT (1/4-20), black cloth | Optics | – | ~$50 |

### 1.4 Adapters (see `adapter-boards.md`)

| # | Item | Status |
|---|---|---|
| A1 | REF-DIST: PPS 5 V fan-out, 10 MHz buffer, reference LED | **Build first** (~$40 for 5 at JLC) |
| A2 | CAM-IO: camera trigger/strobe and photodiode comparator | Build second |
| A3 | REF-WORD reference LED word display | Defer; use a golden unit if possible |
| A4 | PWR-HARNESS: USB-C power injection with data pass-through, Rp select, shunt | Build if needed; the KM003C covers most of it |
| A5 | Antenna split/DC block | Buy (item 4) |
| A6 | Probe access | Buy PCBite (item 14); pogo plate later |

**Approximate total:**

- ~$2.9 k without a scope or thermal camera.
- ~$3.4 k with the SDS804X HD.
- Add ~$0.4 k for the Blackfly option.

---

## 2. Signal levels and cautions (applies to all tests)

| Port / net | Level | Notes |
|---|---|---|
| J3 USB-C | 5 V only, 3 A PD request (R164 22.6 k) | Firmware must **never** request > 5 V |
| J6 trigger IN | 0–5 V logic, comparator threshold ≈ 2.5 V (½ VIN_5V), RC τ ≈ 0.99 µs, ~101 kΩ input | Not an industrial input. Drive at 5 V for the calibrated delay. Short pulses (< ~1 µs) can be rejected. Translation needs GPS power on (U7 is on +3V3_GPS) |
| J7 trigger OUT | 5 V AHCT through 33 Ω, into **high-Z** | **Never terminate in 50 Ω.** U10's /OE is tied to GND: no separate output enable |
| J5 GPS | VCC_RF bias (≈3.3 V through 10 Ω), ≤ 50 mA, **not current-limited** | A shorted antenna burns R5. Use the DC-blocked splitter port when sharing |
| TM3000A PPS / 10 MHz | 3.3 V logic, SMB | Drive impedance unknown. Distribute through A1 |
| TICC inputs | trigger ~1.7 V, 1 MΩ, safe to 5 V | Ref in: 10 MHz, nominally +3 dBm |
| Test pads | 1 mm bare copper, no ground pads | Ground on the SMA shells. Probing CLK_FPGA loads the clock |

STATUS.md cautions, restated as test rules:

1. Hand-solder the B.Cu ground legs of J5/J6/J7 **before** any RF or trigger test (S0).
2. U15 dissipates ~1.2–1.4 W during OCXO warm-up. Measure its temperature at warm ambient (S7, S13).
3. GPIO43 (UART TX) idles high into the unpowered GPS RXD, with no series R. Measure
   the back-power on +3V3_GPS (S1). Rework a series resistor if needed.
4. Keep FPGA LED_OE_N (TP30) and GPIO1/2 high-Z while VIN_5V is off. Measure the
   back-power on +3V3_LOGIC (S1, S3).
5. Never drive GPIO40. Never pull GPIO35 / FPGA ball 35 down. Never drive I_MON (TP12).
6. Boot mode/EN is not reachable from the carrier. Recovery requires the module on the programming carrier.
7. BT1 takes only an ML1220 (rechargeable). Never fit a CR1220.

---

## 3. S0 Incoming inspection (unpowered)

| ID | Check | Method | Pass |
|---|---|---|---|
| S0.1 | Visual / AOI: solder bridges, tombstones, missing parts | 10× loupe / microscope; compare with `fab/calibrator.glb` render | None |
| S0.2 | Orientation of D75, U17, U18, U15, BT1 (the JLC rotation-offset parts), the LEDs and U3/U4 | Compare with the JLC placement preview and the assembly drawing | All correct |
| S0.3 | Hand-assembled parts: Y1 OCXO (pin 1), J8 header, DS1 OLED on 3 mm insulating spacers, J5–J7 SMAs with **top and bottom ground legs soldered** | Visual; continuity from each SMA shell to GND | < 0.5 Ω |
| S0.4 | SJ1 open (adjustable LED_VDD) | Visual / DMM | Open |
| S0.5 | Resistance to GND (DMM, both polarities; record the values): TP1 VBUS, TP2 VIN_5V, TP3 +3V3_LOGIC, TP5 +3V3_GPS, TP6 +3V3_OCXO, LED_VDD (C130) | DMM | No value < 50 Ω (record; compare boards) |
| S0.6 | Module v1 fitted with its 2.0 mm spacer and the H1 clamp; DF40 mated fully | Visual | Flush |
| S0.7 | BT1 **empty** for S1–S6. Fit the ML1220 (+ side up) after S6 passes | – | – |
| S0.8 | Serial/board ID label | Record the module MAC, board number and LED lot | Logged |

Data: a photo set (top, bottom, each SMA), the resistance table, and the board ID.

## 4. S1 First power: current-limited, module only

Setup: bench supply 5.00 V, **limit 300 mA**, through A4 (or a USB-C breakout
with Rp = 56 k, "default USB"). Connect the DUT USB data to the PC for the console
if A4 provides it. Otherwise use the module's existing firmware with the switched
rails off by default (GPIO4/5/6 have pulldowns).

```mermaid
flowchart LR
    PSU["Bench PSU 5.00 V, 0.3 A limit"] --> A4["A4 PWR-HARNESS<br/>(Rp select, shunt, D+/D- pass)"]
    PC["PC USB"] -->|"D+/D- only"| A4
    A4 -->|"USB-C"| DUT["DUT J3"]
    DMM["DMM / scope"] -.-> TP["TP1..TP6, TP12, TP30"]
```

| ID | Check | Expected | Pass |
|---|---|---|---|
| S1.1 | Inrush and steady current | Module only: ESP32-S2 + iCE40 idle, about 30–100 mA (assumption) | < 150 mA, no limit hit |
| S1.2 | TP1 VBUS | 5.0 V | 4.75–5.25 V |
| S1.3 | TP2 VIN_5V, TP3, TP5, TP6, LED_VDD | Off | Each < 0.3 V; **record the exact values (back-power)** |
| S1.4 | TP5 +3V3_GPS with GPIO43 idling high (STATUS caution 3) | Some leakage through the GNSS RXD clamp | < 0.5 V and < 1 mA. If more, rework a 1 k series R on the GPS RX line |
| S1.5 | TP3 +3V3_LOGIC with FPGA unconfigured (R140 pulls /OE high to +3V3_LOGIC) and GPIO1/2 state | ~0 V | < 0.3 V |
| S1.6 | USB enumeration, console, chip ID | ESP32-S2 enumerates | OK |
| S1.7 | TP7/TP8/TP9 enables at boot (scope, single-shot over the power-up) | Low throughout boot | No glitch > 1.0 V for > 1 µs |
| S1.8 | J7 output during the power-up (scope, 1 MΩ) | Low | No pulse > 0.8 V |

## 5. S2 USB-PD contract (HUSB238, read-only)

Setup: PD charger → KM003C → DUT. Firmware reads registers 0x00–0x02 at
100 kHz I²C (`power status`).

| ID | Check | Expected | Pass |
|---|---|---|---|
| S2.1 | PD_STATUS0 (0x00) with a 5 V/3 A source | 0x1A (5 V, 3 A) | Exact, stable in 3 reads 100 ms apart |
| S2.2 | PD_STATUS1 attach bit, SRC_PDO_5V | Attached; 5 V PDO offered | – |
| S2.3 | KM003C PD log | Only a 5 V request; **no > 5 V request at any time**, including reset and replug | Pass/fail (hard requirement) |
| S2.4 | 1.5 A source | 0x00 current code = 1.5 A | Firmware refuses full bring-up; allows only the "OCXO first, then display" policy (STATUS) or stays in low-load |
| S2.5 | Non-PD 5 V source | No PD contract | Stays in low-load diagnostics |
| S2.6 | I²C rise time on TP10/TP11 (VBUS-divider pull-ups, ~8.9 k equivalent) | ~ 1 µs at 100 kHz (assumption) | Meets I²C standard mode (< 1000 ns) |

## 6. S3 FPGA load and SPI ABI self-test (switched power OFF)

| ID | Check | Expected | Pass |
|---|---|---|---|
| S3.1 | CRESET/CDONE load | CDONE high | < 1 s; 100/100 loads |
| S3.2 | `ID` (0x00) | 0x4743414C "GCAL" | Exact |
| S3.3 | `ABI_VERSION` | 0x00010000 | Major = 1 |
| S3.4 | `BUILD_ID` | Matches the gateware git hash | Logged |
| S3.5 | `SCRATCH` patterns: 0x00000000, 0xFFFFFFFF, 0xA5A5A5A5, 0x5A5A5A5A, 32 walking ones, 32 walking zeros, 10⁶ random words | Read back equal | 0 errors at 1, 5 and 10 MHz SCK |
| S3.6 | Unknown address read (e.g. 0x7F) | 0 | Exact |
| S3.7 | `STATUS` with no OCXO (switched rails off) | ocxo_ok = 0, pll_locked = 0, pps_seen = 0 | Exact; display blank |
| S3.8 | `TICK_HZ` | **80 000 000 per the ABI** (but `timing-and-displays.md` describes raw 10 MHz ticks) | Record. If 10 MHz, update the timing budget (100 ns quantization) |
| S3.9 | Watchdog: stop kicking for > 2 s with `display_enable` and `trig_out_enable` set | Both forced off; `watchdog_expired` set | Exact |
| S3.10 | Outputs safe: TP30 LED_OE_N high, TP23 OUT_FPGA low, J7 low, during and after configuration | – | Scope single-shot, no glitch |
| S3.11 | +3V3_LOGIC back-power with the FPGA configured but VIN_5V off (STATUS caution 4) | < 0.3 V | Pass |

## 7. S4 LOAD_ON, eFuse and current monitor; S5 rails, DAC and OLED

Setup: PD 5 V/3 A charger through the KM003C (VBUS current log at ≥ 10 Sa/s).
Scope ch1 TP7 (GPIO4), ch2 TP2 VIN_5V, ch3 TP3, ch4 VBUS (TP1).

| ID | Check | Expected | Pass |
|---|---|---|---|
| S4.1 | VIN_5V ramp after GPIO4 high | ~12 ms nominal eFuse ramp | 5–30 ms, monotonic |
| S4.2 | VBUS droop at enable | Small | Droop < 250 mV; no PD renegotiation or brownout |
| S4.3 | TP3 +3V3_LOGIC | 3.3 V (AP2112) | 3.20–3.40 V |
| S4.4 | I_MON offset with all loads off (GPIO3 ADC) | ≈ 0 mV | Record the offset |
| S4.5 | **I_MON gain calibration.** Sequence: logic only → +GPS → +OCXO (warm-up, ~0.64 A expected) → +LEDs all on at DAC 0. At each step take ΔI_VBUS (KM003C) vs ΔV_ADC. Nominal 226.32 mV/A (mirror 249–304 µA/A) | slope 206–249 mV/A | Fit R² > 0.999. Store the per-board gain |
| S4.6 | Total VBUS current, worst case (OCXO warm-up + all LEDs + Wi-Fi TX) | ~1.6 A (STATUS post-order review) | < 2.0 A; eFuse current < 2.0 A (min limit 2.29 A) |
| S5.1 | LED_VDD vs U18 DAC code 0 / 1024 / 2048 / 3072 / 4095, with V_DAC = code/4096 × 3.3 V | 4.67 V − 0.540 × V_DAC: 4.67 / 4.22 / 3.78 / 3.33 / 2.89 V | Within ±3 %; monotonic |
| S5.2 | Power-up DAC level (EEPROM factory mid-scale) | ≈ 3.8 V | ±5 % |
| S5.3 | U17 temperature at the worst LED_VDD (~3.7 V, all LEDs on) | ≤ 0.25 W dissipation | Case < 70 °C at 25 °C ambient |
| S5.4 | OLED init (address 0x3C; check 0x3D), test screen, blank/unblank | Readable | OK; I²C rise time < 1 µs |
| S5.5 | Ripple on TP2, TP3, LED_VDD with all LEDs toggling at 1 kHz (pattern mode) | – | < 50 mV pk-pk on TP3 |

## 8. S6 GPS (MAX-M10S)

Setup: shared antenna, DUT on the DC-blocked splitter port (or its own active
antenna for S6.4). TICC chA = reference PPS (A1), chB = TP13 PPS_SRC via PCBite.
UART sniffer on TP25.

| ID | Check | Expected | Pass |
|---|---|---|---|
| S6.1 | TP5 +3V3_GPS after GPIO6 high | 3.3 V | 3.20–3.40 V |
| S6.2 | MON-VER at 38400, then the configuration sequence with ACK + VALGET readback for each key (`m10-startup-commands.json`); move to 115200 | All ACK-ACK; readback equal | 100 % |
| S6.3 | RESET_N (TP27) via GPIO42 open-drain, ≥ 1 ms low | Receiver restarts | OK |
| S6.4 | Antenna bias: V across R5 (10 Ω) gives I_ant; voltage at C10 | I_ant ≤ 50 mA | Record. < 50 mA |
| S6.5 | Cold-start TTFF (no BT1), clear sky via the outdoor antenna | ~30 s class (assumption) | < 120 s |
| S6.6 | C/N0 of the top 4 SVs (NAV-SAT), MON-RF AGC/jamming | > 40 dB-Hz with the outdoor antenna | Record; compare with the reference |
| S6.7 | PPS at TP13 and TP14 (FPGA side) and TP15 (ESP side): rise time and amplitude | 3.3 V CMOS, 100 ms when locked; nothing before lock (LEN_TP1 = 0) | Rise < 20 ns; no unlocked pulses |
| S6.8 | PPS vs reference over 24 h (shared antenna; see `master-clock.md` cross-check) | Mean ≲ 50 ns, RMS ≲ 30 ns | Mean < 100 ns; p99 < 150 ns (provisional) |
| S6.9 | qErr from TIM-TP: correction sign verified against S6.8 data | Correcting reduces RMS | Record sign convention |
| S6.10 | Fit the ML1220 in BT1. Power-cycle GPS off for 10 min, then hot start | V_BCKP ≈ 3.0 V | TTFF < 5 s. **Note** the doc inconsistency: retention is "~3 weeks" in the board README vs "~1.5 days" in the integration README. Measure the cell voltage decay over a 72 h off-test |
| S6.11 | PPS LED D74 | Blinks 100 ms/s when locked; visible through the case window | Visual |

## 9. S7 OCXO warm-up, temperature and 10 MHz

Setup: thermocouples on the U15 tab copper, the Y1 lid and the board near U17.
KM003C VBUS log. Scope on TP16 CLK_FPGA (low-capacitance probe; this loads the
clock) and the reference 10 MHz on another channel. DUT trigger-out programmed
as a free-running 1 Hz in tick space → TICC chB, with the reference PPS on chA.

| ID | Check | Expected | Pass |
|---|---|---|---|
| S7.1 | TP6 +3V3_OCXO after GPIO5 high | 3.3 V | 3.135–3.456 V (AOC97 Vdd range) |
| S7.2 | Warm-up current profile from a 25 °C cold start | Peak ≈ 0.64 A (2.1 W/3.3 V); steady ≤ 0.24 A | Peak < 0.75 A; settles within 5 min |
| S7.3 | U15 temperature through warm-up at 25 °C, then **at 40 °C ambient** (S13.1) | ~1.1–1.4 W dissipation; the 55–63 °C rise in the TI reference figure is not validated | U15 tab < 100 °C at 40 °C ambient (target T_J < 125 °C with margin) |
| S7.4 | 10 MHz at TP16: amplitude, rise time, duty cycle | VOH ≥ 2.4 V, tr ≤ 6 ns, 45–55 % (datasheet) | Within spec |
| S7.5 | Frequency vs the reference during warm-up (TICC slope of trigger-out 1 Hz, or scope phase drift vs the reference 10 MHz) | Within 0.1 ppm by 3 min (AOC97 note 5); initial tolerance ±1 ppm | < 0.1 ppm at 5 min; < 10 ppb at 30 min (provisional) |
| S7.6 | `STATUS.ocxo_ok`, `pll_locked`; `PPS_PERIOD` mean and SD over 600 s | TICK_HZ ± (initial offset) | Consistent with S7.5 |
| S7.7 | Short-term stability: TDEV/ADEV of the trigger-out 1 Hz vs the reference PPS, 1–1000 s | Limited by tick quantization at τ = 1 s | Record (baseline for holdover) |

## 10. S8 Display walk, /OE and optical edges

| ID | Check | Expected | Pass |
|---|---|---|---|
| S8.1 | Power-up with switched rails cycling ×20; camera at 120 fps and photodiode on one LED | No startup flash | 0 flashes |
| S8.2 | Walking one (CONTROL mode 3 / `led walk`) | Four LEDs in exactly one column; bit 15 at the left | Exact for all 16 |
| S8.3 | Patterns 0x0001, 0x8000, 0x5555, 0xAAAA, all-on briefly | Correct LEDs | Exact |
| S8.4 | All-on current at DAC 0 | 0.21–0.31 A extra | Within range; record |
| S8.5 | Per-LED brightness uniformity (camera flat-field, webcam method §5.1) at DAC 0 and DAC 3072 | Bin spread | Record; max/min < 2.0 at DAC 0 (provisional) |
| S8.6 | /OE blanking: TP30 high blanks both buffers | All off | OK |
| S8.7 | Optical edge timing per column vs reference PPS (photodiode; webcam method §7.1); both edges | δ_disp a few hundred ns; skew < 100 ns | \|δ_disp\| < 1 µs; skew < 200 ns |
| S8.8 | Turn-on overshoot / ringing from the 47 pF speed-up caps (photodiode) | – | Record. Decide whether to change to 33/22 pF |
| S8.9 | Time mode word sanity: `DISPLAY_WORD` (0x13) vs the decoded camera word | Equal within decode σ | OK |

## 11. S9 Trigger IN

Setup: A1 OUT1 (5 V PPS) → J6. Scope ch1 = A1 OUT3, ch2 = TP19 TRIG_CMP,
ch3 = TP20 TRIG_3V3, ch4 = TP18 TRIG_2V5. For the rate tests a function
generator or DUT trigger-out loopback replaces A1.

| ID | Check | Expected | Pass |
|---|---|---|---|
| S9.1 | TP18 threshold | ½ VIN_5V ≈ 2.5 V | 2.4–2.6 V |
| S9.2 | Delay from SMA to TP19 and TP20, at 5 V and at 3.3 V drive | ≈ 0.70 µs + comparator/translator at 5 V; ≈ 1.43 µs at 3.3 V | Record both (calibration constants) |
| S9.3 | Minimum pulse width captured | ~1 µs (RC) | Record the 50 % capture width |
| S9.4 | FIFO capture of type 2/3; `TRIG_COUNT` | One record per edge | 100 % over 10⁴ isolated edges at 0.3 Hz, away from epoch boundaries |
| S9.5 | TIM-TM2 match for isolated edges | FPGA vs TM2 within accuracy + path offset | ≥ 99.9 % matched; residual RMS < 100 ns |
| S9.6 | Bursts: 10 Hz, 100 Hz, 1 kHz, 10 kHz for 10 s each; then an overflow test | FIFO ≥ 256 records; overflow sets the sticky flag and `overflow_before` | No silent loss; counts reconcile |
| S9.7 | Edge coincident with PPS (±1 tick) | Defined in HDL, deterministic | Matches the HDL spec |
| S9.8 | 64-bit tick rollover (forced by test gateware with a preset counter) | Continuous | Pass |
| S9.9 | GPS power off → trigger input unavailable (U7 on +3V3_GPS) | Documented behaviour | Firmware reports it |

## 12. S10 Trigger OUT and loopback

| ID | Check | Expected | Pass |
|---|---|---|---|
| S10.1 | J7 levels into 1 MΩ | 0 / 5 V | VOH > 4.4 V; VOL < 0.4 V |
| S10.2 | Scheduled pulse at UTC second + offset (0, 0.25 s, 0.999 s); width 1 µs–100 ms | – | Edge error vs reference < 200 ns after calibration |
| S10.3 | Periodic: 1 Hz, 1 kHz | Exact period in ticks | No missing pulses over 24 h |
| S10.4 | Late or out-of-range schedule | Rejected | No pulse |
| S10.5 | Loopback J7 → J6 (0.3 m SMA): type 4 vs type 2 records | out + in path delay | Constant within ±25 ns |
| S10.6 | Reset/OTA/watchdog while armed | Output low, no runt pulse | Scope single-shot, 20 trials |

## 13. S11 Timing accuracy vs reference (core acceptance)

Run in the order listed. The detailed procedures are in `webcam-method.md` §7–8.

| ID | Quantity | Method | Pass (provisional) |
|---|---|---|---|
| S11.1 | DUT GNSS PPS vs reference | S6.8 | Mean < 100 ns, p99 < 150 ns |
| S11.2 | FPGA PPS capture consistency (`PPS_TICK` deltas vs TICC) | Compare the DUT PPS records with the TICC chB timestamps | Residual RMS ≤ tick/√12 + 10 ns |
| S11.3 | Display vs UTC, photodiode (all-off edge) | §7.1 | \|δ_disp\| < 1 µs; drift < 100 ns/h |
| S11.4 | Display vs UTC, camera differential and absolute | §6.1, §6.3 | Agrees with S11.3 within 1 µs |
| S11.5 | Trigger-in accuracy | (c) | Calibrated delay stable ±50 ns RMS; 0 missed in 24 h |
| S11.6 | Trigger-out accuracy | (d) | \|mean\| < 200 ns; RMS < 50 ns |
| S11.7 | Event UTC assignment: reference PPS on J6 → `/api/events` UTC equals an integer second | – | \|frac\| within S11.5 limits; integer second correct for 86 400/86 400 |

## 14. S12 Wi-Fi, HTTP API and NTP

| ID | Check | Pass |
|---|---|---|
| S12.1 | `/api/status`, `/api/time`, `/api/gps`, `/api/timemarks`, `/api/events`, `/api/trigger/out`, `/api/display`, `/api/calibration/session` and SSE all respond per the firmware schema | 100 % of the schema tests |
| S12.2 | SSE stream continuity over 24 h (sequence numbers) | Gaps only with explicit loss counters |
| S12.3 | API load (10 req/s) during trigger bursts does not affect FPGA capture | Counts reconcile |
| S12.4 | NTP accuracy vs the reference ((e) in the webcam method) | Median \|θ\| < 1 ms; p95 < 5 ms; correct stratum and LI semantics |
| S12.5 | Wi-Fi TX current peaks inside the USB budget (KM003C) | No brownout |

## 15. S13 Environmental, holdover and soak

| ID | Condition | Measurements | Pass (provisional) |
|---|---|---|---|
| S13.1 | Warm box at 40 °C, case closed, 4 h, from a cold start | U15/Y1 temperatures, VBUS current, OCXO frequency (TICC), PPS vs reference, display δ | U15 tab < 100 °C; no thermal cycling or frequency upset (no steps > 1 ppb) |
| S13.2 | Case open vs closed at 25 °C | Same as S13.1 | Record the difference |
| S13.3 | Draft test: a fan across the case | OCXO frequency | Record ppb/step |
| S13.4 | Holdover 1 h / 4 h / 24 h at 23 ± 1 °C after a 24 h soak ((f) in the webcam method), with firmware PHASE_ADJ correction off and then on | Display and trigger-out error vs reference; HOLDOVER flags; reported uncertainty | < 15 µs at 1 h; < 100 µs at 24 h (with correction); flags correct |
| S13.5 | Holdover 1 h in the 40 °C box | Same | Record |
| S13.6 | GNSS loss and reacquisition (unplug/replug the antenna 10 times) | Requalification, no false second | 0 false seconds; requalifies within the firmware policy |
| S13.7 | 72 h soak, all functions, trigger loopback at 1 Hz | Everything | No resets, no lost events, no FIFO overflow |

## 16. S14 Fault injection

| ID | Fault | Expected behaviour |
|---|---|---|
| S14.1 | USB detach/reattach while running | Clean restart; outputs defined |
| S14.2 | Source changes to a 1.5 A contract (switch chargers) | Load shedding per policy; display off before OCXO |
| S14.3 | Brownout: bench PSU via A4, ramp 5.0 → 4.0 V | No > 5 V request; defined reset; no output runt |
| S14.4 | ESP reset (console) with the display and trigger-out active | FPGA watchdog blanks the display and disables the output within 2 s |
| S14.5 | OCXO disabled while running (GPIO5 low via the console) | `ocxo_ok` = 0; display blanks; events marked invalid |
| S14.6 | GNSS reset during a capture session | Session discontinuity recorded |
| S14.7 | OTA update and rollback | Shutdown sequence first; versions logged |
| S14.8 | Antenna short: **do not test on the DUT.** VCC_RF is not current-limited | Document only |

## 17. Data to record

Each test writes one JSON-lines file per run under
`validation/data/<board>/<date>/<test-id>.jsonl` (to be created when data
exists). The files contain the following.

- **Header:**
  - board ID, module MAC, firmware git hash, FPGA `BUILD_ID`, ABI, `TICK_HZ`, calibration ID;
  - operator, date, ambient temperature;
  - reference state: TM3000A lock, constellation set, antenna delay setting;
  - every cable and adapter in the path with its measured delay;
  - instrument settings (scope timebase and probe; TICC mode and reference);
  - camera model and settings (if used), brightness DAC code.
- **Samples:**
  - raw values: TICC timestamps, scope measurements, API JSON, raw UBX
    (TIM-TM2, TIM-TP, NAV-PVT, NAV-TIMEGPS), ROI intensities;
  - derived values with their formula version.
- **Result:** pass/fail per criterion, with the measured value, the limit and the limit version.
- **Photos** of the setup for every timing test.

Summary per board: an acceptance table (S0–S14) with the measured values and
the calibration constants:

- trigger-in delay at 5 V and at 3.3 V;
- trigger-out delay;
- δ_disp per column;
- I_MON gain and offset;
- antenna cable delay used.

---

## 18. Connection diagrams per test group

### Power bring-up (S1–S5)

```mermaid
flowchart LR
    CHG["PD charger 5V/3A"] --> KM["KM003C"]
    KM --> DUT["DUT J3"]
    PSU["Bench PSU (S1, S14.3)"] --> A4["A4 harness"] -.->|alt| DUT
    PC["PC (console)"] -.->|"USB data"| A4
    SC["Scope: TP7, TP2, TP3, TP1"] -.-> DUT
    TC["Thermocouples U15/U17"] -.-> DUT
```

### GPS and PPS (S6, S11.1)

```mermaid
flowchart LR
    ANT["Outdoor antenna"] --> SPL["LDCBS1X2"]
    SPL -->|"J1 DC pass"| TM["TM3000A"]
    SPL -->|"J2 DC block"| J5["DUT J5"]
    TM -->|"PPS"| A1["A1"] -->|"PPS"| TA["TICC chA"]
    TM -->|"10 MHz"| A1 -->|"10 MHz, 6 dB pad"| TR["TICC ref"]
    TP13["DUT TP13 PPS_SRC (PCBite)"] --> TB["TICC chB"]
    TP25["TP25 GPS_TX"] --> UART["USB-UART RX"] --> PC["PC"]
    TA --> PC
    TB --> PC
```

### OCXO and holdover (S7, S13.4)

```mermaid
flowchart LR
    TM["TM3000A"] -->|"PPS / 10 MHz"| A1["A1"]
    A1 -->|"PPS"| TA["TICC chA"]
    A1 -->|"10 MHz"| TR["TICC ref + scope ref"]
    J7["DUT J7: 1 Hz in tick space"] -->|"1 MΩ"| TB["TICC chB"]
    A1 -->|"PPS 5 V"| J6["DUT J6 (DUT's own view of its error)"]
    PD["Photodiode on 1 LED"] --> A2["A2 comparator"] -->|"optional"| SC["Scope ch2"]
```

### Trigger IN/OUT (S9, S10, S11.5–11.6)

```mermaid
flowchart LR
    A1["A1 OUT1 5 V PPS"] --> J6["DUT J6"]
    A1 -->|"OUT2"| TA["TICC chA"]
    J7["DUT J7"] -->|"1 MΩ tee"| TB["TICC chB"]
    J7 -.->|"loopback SMA (S10.5)"| J6
    SC["Scope: A1 OUT3, TP19, TP20, TP18"] -.-> J6
```

### Display and camera (S8, S11.3–11.4)

```mermaid
flowchart LR
    TM["TM3000A"] --> A1["A1"]
    A1 -->|"PPS"| SC["Scope ch1"]
    PD["DET36A2 on LED (r,k)"] -->|"50 Ω"| SC2["Scope ch2"]
    A1 -->|"PPS 5 V"| GOLD["Reference word display<br/>(golden unit J6 or A3)"]
    DUT["DUT display"] --- F(("frame"))
    GOLD --- F
    F --> CAM["B0332 / Pi GS / Blackfly"]
    CAM -->|"strobe (Blackfly)"| A2["A2"] -->|"5 V"| TB["TICC chB / DUT J6"]
    A1 -->|"PPS"| A2 -->|"trigger (Pi GS XTR)"| CAM
    CAM --> PC["PC (PTP-disciplined)"]
```

### NTP (S12.4)

```mermaid
flowchart LR
    TM["TM3000A"] -->|"PTP over a direct GbE cable"| I210["PC I210"]
    TM -->|"NTP"| PC["PC chrony / ntp_probe"]
    AP["2.4 GHz AP"] --- PC
    DUT["DUT Wi-Fi NTP"] -.-> AP
```

---

## 19. Open issues found while writing this plan

1. **Tick rate ambiguity.** The ABI says an 80 MHz PLL tick; `timing-and-displays.md`
   says 100 ns raw ticks. S3.8 resolves this on hardware. It changes the timing
   budgets by 8×.
2. **PHASE_INC quantization.** `round(2^48 / TICK_HZ)` gives a rate resolution
   of 1.4×10⁻⁷ at 80 MHz (1.8×10⁻⁸ at 10 MHz). This is harmless while
   `pps_align` is on, but in holdover it is ~0.5 ms/h unless the firmware applies
   PHASE_ADJ corrections or the gateware widens the accumulator. S13.4 tests it.
3. **The holdover display policy** blanks the calibrated display, so S13.4 needs a
   labelled test mode that keeps it running.
4. **BT1 retention.** The board README says "~3 weeks"; the integration README
   shutdown section says "about 1.5 days". S6.10 measures it.
5. **Integration README bring-up step 7** refers to "GPS reset40". Reset is GPIO42
   (J1.25); GPIO40 is the trigger input and must never be driven.
6. **External PPS source for a golden unit.** A gateware option to take PPS from
   J6 (`pps_source = ext`) would turn a beta board into a reference word display
   (webcam method §6.1) with no new hardware.
7. **The firmware API schema** is not published yet. The endpoint fields in the
   webcam method are assumptions.
