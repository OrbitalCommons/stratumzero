# Adapter boards and fixtures for beta bring-up

The rule is to buy when an off-the-shelf part does the job, and to build only where
the DUT's specific levels or timing make generic parts unsuitable.

**Part numbers.**
- LCSC numbers marked **(proj)** are taken from this project's own JLCPCB BOM
  (`boards/stratumzero/fab/jlcpcb/BOM_calibrator.csv`). They were already
  used and assembled on the DUT, so their footprints and libraries exist in
  `Calibrator.pretty` / `Calibrator.kicad_sym`.
- Everything else is marked **(select)** and needs a part number and stock check
  before ordering.
- No Digi-Key numbers were verified for this document.

Related: [test plan](test-plan.md) · [webcam method](webcam-method.md) · [master clock](master-clock.md)

## Summary and build order

| ID | Adapter | Needed for | Off-the-shelf alternative | Decision |
|---|---|---|---|---|
| **A1** | **REF-DIST:** PPS fan-out at 5 V, 10 MHz buffer, reference LED | S6, S7, S9–S13; webcam §6–8 | TM2503B ($299.99, 3 × PPS/10 MHz, BNC 50 Ω). Its PPS amplitude into high-Z is unstated and it has no LED | **Build first.** ~$40 for 5 assembled boards (estimate) |
| **A2** | **CAM-IO:** camera trigger out (open-drain / 3.3 V / 1.8 V), strobe in → 5 V, flash LED, photodiode comparator | Webcam §6.2–6.3, §7; S8.7; S13.4 | Bidirectional level-shifter breakouts (BSS138 type) for triggers only. They are too slow and too undefined for ns-level strobe timing | **Build second**, once the camera is chosen |
| **A3** | **REF-WORD:** reference LED word display locked to reference 10 MHz + PPS | Webcam §6.1 (differential method) | **A "golden" beta unit taking PPS from J6** (gateware option `pps_source = ext`). No other off-the-shelf equivalent found | **Defer.** Prefer the golden unit; build A3 only if the gateware option is not available |
| **A4** | **PWR-HARNESS:** USB-C power injection from a bench PSU with data pass-through, Rp select and shunt | S1, S14.3 brownout | KM003C inline with a PD charger (covers S2–S13). Hand-wired USB-C breakouts | **Build only if needed.** Hand-wire from breakouts first |
| **A5** | GNSS antenna split / DC block | S6.8, master-clock cross-check | GPS Networking LDCBS1X2 (one port DC-pass, one port DC-blocked with a 200 Ω load), or Mini-Circuits splitter + BLK-89-S+ | **Buy.** No board |
| **A6** | UART / probe access to the 24 bare test pads | S1–S11 | Sensepeek PCBite + SP10 probes (~$129) | **Buy PCBite now.** Pogo-pin plate later for production test |

Recommended order: **A1** (this week, so it is ready when the reference arrives).
Then **A2** (with the camera). **A4** and **A3** only if the gaps appear.
Buy A5 and A6.

**Interim before A1 arrives:**
- Drive J6 straight from the TM3000A PPS (3.3 V). Record that the nominal
  threshold latency is then ≈1.43 µs instead of ≈0.70 µs, with 3× the amplitude
  sensitivity (`webcam-method.md` §8c).
- Use BNC tees for fan-out into 1 MΩ loads only.

---

## A1 REF-DIST: PPS / 10 MHz distribution and level translation

**Purpose.** It solves four problems:
- The TM3000A outputs are 3.3 V logic on SMB, with unknown drive.
- The DUT trigger input wants a 0–5 V edge. With 5 V drive its delay is about
  half that of 3.3 V drive, and about 3× less sensitive to amplitude.
- The TICC, scope, DUT and reference LED each need their own copy of the PPS,
  with matched, calibrated skew.
- The TICC reference wants a ~+3 dBm 10 MHz.

```mermaid
flowchart LR
    PPSIN["PPS in (SMA)<br/>from TM3000A SMB-SMA<br/>opt. 49.9 Ω term (jumper)"] --> STAR(("star node,<br/>equal trace lengths"))
    STAR --> B1["SN74AHCT1G125 @5 V"] -->|"33 Ω"| O1["OUT1 5 V → DUT J6"]
    STAR --> B2["SN74AHCT1G125 @5 V"] -->|"33 Ω"| O2["OUT2 5 V → TICC chA"]
    STAR --> B3["SN74AHCT1G125 @5 V"] -->|"33 Ω"| O3["OUT3 5 V → scope ch1"]
    STAR --> B4["SN74AHCT1G125 @5 V"] -->|"100 Ω gate"| Q["AO3400A"] --> LED["Reference LED cell<br/>(= DUT LED cell)"]
    REFIN["10 MHz in (SMA)<br/>opt. 49.9 Ω term"] --> C1["SN74LVC1G17 @3.3 V"] -->|"33 Ω + 6 dB π pad footprint"| R1["REF1 → TICC ref"]
    REFIN --> C2["SN74LVC1G17 @3.3 V"] -->|"33 Ω + π pad footprint"| R2["REF2 → scope 10 MHz in"]
    USB["USB-C 5 V (sink, 2 × 5.1k Rd)"] --> V5["5 V rail"] --> LDO["AP2112K-3.3"] --> V33["3.3 V rail"]
```

Design notes:

- The **AHCT inputs** are TTL-threshold and accept 3.3 V logic at 5 V Vcc, so no
  extra translator is needed. Each output drives a coax into a 1 MΩ or ~101 kΩ
  load, series-terminated by 33 Ω, the same as the DUT's J7.
- **Do not terminate the outputs in 50 Ω** (see test plan §2).
- **The reference LED cell copies a DUT display cell exactly**: YLED1206G,
  470 Ω 1 %, 47 pF C0G across it, 100 nF local bypass, AO3400A with a 100 Ω gate
  resistor and a 100 kΩ pulldown. Its optical delay therefore matches the DUT's
  `δ_LED`, and it can be checked with the same photodiode.
- The LED is on for the 500 ms high half of the TM3000A PPS. Optionally add a
  jumper to an RC one-shot (~2 µs) for the flash-scan method. Put it on A2 if
  board space is tight.
- **Skew:** route the four AHCT inputs from one star node with equal lengths.
  Expect < 1 ns output-to-output (calculated from the routing; the AHCT part-to-part
  propagation spread is a few ns). Measure each output against OUT3 once on the
  scope and record the values.
- Footprint for an **SMB jack** in parallel with each SMA input (select), so it
  can be cabled straight from the TM3000A.
- Size about 60 × 40 mm, 2-layer, solid ground plane on the bottom. Edge SMAs on
  two sides.

Key parts:

| Function | Part | LCSC |
|---|---|---|
| PPS buffers (×4) | SN74AHCT1G125DBVR | C7484 (proj) |
| 10 MHz buffers (×2) | SN74LVC1G17DBVR | C7836 (proj) |
| 3.3 V LDO | AP2112K-3.3 | C51118 (proj) |
| Reference LED switch | AO3400A | C20917 (proj) |
| Reference LED | YLED1206G green 1206 | C30584801 (proj) |
| LED resistor 470 Ω 1 % 0805, 47 pF C0G 0805 | as DUT | see DUT BOM (proj) |
| Series 33 Ω / 100 Ω / 100 kΩ / 1 kΩ 0805 | – | C17634 / C105577 / C96346 / C17513 (proj) |
| 100 nF / 10 µF / 4.7 µF 0805 | – | DUT BOM (proj) |
| SMA edge jacks (×8) | Amphenol 132289 (edge launch, 1.57 mm board) | C3172723 (proj; hand-solder the B.Cu legs as on the DUT) |
| USB-C receptacle (power only) | HRO TYPE-C-31-M-12 | C165948 (proj) |
| 5.1 kΩ Rd (×2), 49.9 Ω 0805 terminations, π-pad resistors | – | (select) |

Off-the-shelf alternative: **TM2503B** (https://timemachinescorp.com/product/tm2503-10mhz-distribution-amplifier/,
$299.99). It has 3 × BNC 50 Ω outputs, a 33 ns PPS delay and a filtered 10 MHz sine.

- It suits the TICC and scope.
- It is **not** a drop-in for DUT J6: its PPS amplitude into high-Z is not
  published, and it has no LED.
- If bought, A1 is still useful as the 5 V/LED stage.

---

## A2 CAM-IO: camera trigger, strobe, flash and photodiode front-end

**Purpose:** tie camera exposures to the reference or to the DUT time scale.

```mermaid
flowchart LR
    TIN["TRIG IN (SMA)<br/>5 V from DUT J7 or A1"] --> S1["SN74LVC1G17 @3.3 V<br/>(5 V-tolerant input)"]
    S1 --> OD["AO3400A open-drain → CAM_TRIG_OD<br/>(Pi GS XTR: low = expose)"]
    S1 --> PP33["CAM_TRIG_3V3 push-pull (33 Ω)"]
    S1 --> L18["SN74LVC1G17 @1.8 V (opt.) → CAM_TRIG_1V8"]
    S1 --> FL["Flash LED driver<br/>AO3400A + LED + R (or DUT LED cell)"]
    STR["STROBE IN<br/>camera ExposureActive<br/>(opto open-collector or 3.3 V)"] --> PU["Selectable pull-up 1 k to 5 V / 3.3 V"] --> B5["SN74AHCT1G125 @5 V"] -->|"33 Ω"| SOUT["STROBE OUT 5 V → DUT J6 / TICC chB"]
    PDIN["PD IN (SMA, 50 Ω)<br/>DET36A2"] --> CMP["TLV3501 comparator<br/>threshold trimmer 5–500 mV"] --> B6["SN74AHCT1G125"] -->|"33 Ω"| POUT["PD OUT 5 V → TICC / DUT J6"]
```

Design notes:

- **Raspberry Pi GS camera (IMX296).** XTR is a **1.8 V** input, and the exposure
  equals the low-pulse width + 14.26 µs. R11 must be removed if Q2 is fitted
  (verified, Raspberry Pi documentation).
  - Use CAM_TRIG_OD (the open-drain pulls XTR low while TRIG IN is high). The DUT
    trigger-out width then sets the exposure, and its scheduled start sets the
    UTC of the exposure.
  - Whether XTR has an on-board pull-up is **unverified**. Fit a 10 kΩ pull-up to
    a 1.8 V reference (select an LDO, or take 1.8 V from the camera board's test
    point) behind a DNP jumper.
- **Arducam B0332.** The trigger port level and polarity are unverified (the
  documentation page could not be retrieved). Provide both the 3.3 V push-pull
  and the open-drain outputs, and choose after measuring the camera.
- **Blackfly S strobe.** The opto-isolated output is open-collector. Use the
  pull-up option to 5 V. Prefer the non-isolated GPIO line (faster) where the
  camera configuration allows it. Measure the strobe delay against the flash scan.
- **Photodiode comparator.** The TLV3501 (4.5 ns class, already on the DUT,
  C193413) turns the DET36A2 signal into a clean logic edge for the TICC.
- **Rise-time revision (2026-10-20, see [calibration-strategy.md](calibration-strategy.md) §4.4):**
  use a Thorlabs DET10A2 (1 ns rise) rather than the DET36A2 (14 ns) when
  measuring LED rise; replace the threshold trimmer with a PC-settable
  threshold (e.g. an MCP4725 I²C DAC through a USB-I²C bridge, or the
  existing trimmer plus a test point for manual stepping) so the TICC can
  sample the edge by threshold sweep; and route a copy of PD OUT to the
  ZED-F9T EXTINT for a TICC-free UTC time mark (8 ns resolution).
  This allows continuous logging of the display edge during holdover (S13.4).
  Add a hysteresis resistor and a threshold test point.
- **Built form (2026-10-21):** the A1 PPS fan-out and this A2 comparator are built
  as one dead-bug board next to the SparkFun ZED-F9T breakout, with a trimmer
  threshold and a test point (automated sweeps drive the test point from a
  programmable supply). Wiring diagram:
  [boards/reference-fixture](../boards/reference-fixture/README.md).
- **Flash LED.**
  - Option 1: copy the DUT LED cell (keeps `δ_LED` matched).
  - Option 2: a brighter pad for short (≤ 2 µs) flashes, e.g. a 3535 green
    power LED at 200–500 mA pulsed from 5 V (select). This needs a local 100 µF
    reservoir and a series R sized for the pulse current.
- Power from USB-C 5 V. The 1.8 V LDO is optional (select).

Key parts: SN74LVC1G17DBVR C7836 (proj), SN74AHCT1G125DBVR C7484 (proj),
AO3400A C20917 (proj), TLV3501AIDBVR C193413 (proj), YLED1206G C30584801 (proj),
Amphenol 132289 SMA C3172723 (proj), AP2112K-3.3 C51118 (proj); a 1.8 V LDO,
the power LED, trimmer and terminals are (select).

Off-the-shelf alternative:
- Generic BSS138 level-shifter breakouts handle the camera **trigger** direction
  if a µs-level, pull-up-defined edge is acceptable. Their rise time depends on
  the pull-up and load, which makes them unsuitable for the strobe and photodiode
  paths.
- A Blackfly S makes the strobe direction mostly unnecessary, because it can be
  wired with a pull-up straight into J6. A2 still provides the clean 5 V and
  the TICC output.

---

## A3 REF-WORD: reference LED word display

**Purpose.** It shows a 16-bit sub-second word **driven only by the reference**
(TM3000A 10 MHz + PPS), so the webcam differential method (`webcam-method.md`
§6.1) can cancel all camera timing.

**Preferred no-build alternative: the golden unit.** One beta calibrator gets a
gateware/firmware mode that uses **J6 as its PPS source** (`pps_source = ext`),
with J6 fed the reference PPS from A1 OUT1.

- Its display then runs on its own OCXO, disciplined to the reference PPS.
- The LED cells and mechanical layout are identical to the DUT, so `δ_LED` and
  the decoder geometry match.
- The cost is a gateware mux and a firmware flag. It is not in ABI 1.0, so it
  is a proposed feature.

If a separate board is needed:

```mermaid
flowchart LR
    R10["10 MHz (A1 REF2)"] --> FPGA["iCE40 dev board<br/>(e.g. iCEBreaker / UP5K eval; select)<br/>10 MHz on a global-buffer pin"]
    PPS["PPS (A1 OUT, divided to 3.3 V or via SN74LVC1G17)"] --> FPGA
    FPGA -->|"16 data + /OE"| BUF["2 × SN74LVC541A"] --> MOS["16 × AO3400A"] --> LEDS["16 × 2 LED cells<br/>6 mm column pitch, 12 mm row pitch<br/>(same as DUT)"]
```

- **Gateware.** The word must be exactly `floor(frac × 65536)` at 10 MHz:
  - 65536/10⁷ = 4096/625 000, so an accumulator that adds 4096 per 10 MHz tick
    and increments the word on each wrap of 625 000 is **exact**, with no rate
    quantization.
  - Align it on the PPS rising edge: reset the word and the accumulator.
  - Blank the display if the PPS is missing for more than 1.5 s.
- **LED cell:** a copy of the DUT cell (YLED1206G C30584801, 470 Ω 1 %, 47 pF,
  100 nF, AO3400A C20917, SN74LVC541APWR C113281; all proj).
- Two rows are enough. Use the same pitch and window size, and a 3D-printed face
  that matches the DUT case window face.
- **Calibrate it once:** photodiode on the all-off edge vs reference PPS (expect
  ~100–200 ns). Store that per column.

---

## A4 PWR-HARNESS: bring-up power injection and current sense

**Purpose:**
- Current-limited first power (S1) and controlled brownout ramps (S14.3) from a
  bench supply.
- USB console data to the PC at the same time.

PC ports cannot supply 3 A, and a PD charger cannot be current-limited or ramped,
hence this harness.

```mermaid
flowchart LR
    PC["PC USB-C/A"] -->|"D+ / D− / GND only"| H["Harness"]
    PSU["Bench PSU (banana)"] -->|"VBUS"| SH["Shunt 20 mΩ + sense TPs<br/>(opt. INA226-class monitor)"] --> H
    H -->|"CC: Rp select 56k / 22k / 10k to VBUS<br/>(default / 1.5 A / 3 A Type-C)"| OUT["USB-C plug or receptacle → DUT J3"]
    H -->|"VBUS, GND, D+, D−"| OUT
```

Notes:

- **No PD source here.** HUSB238 reports only the Type-C current advertisement
  (PD_STATUS1 bits 1:0). Per the power policy the firmware stays in low-load. The
  harness is therefore for S1 (module only) and brownout tests, unless the
  firmware has an explicit, logged **bench override** that accepts a Type-C 3 A
  advertisement. Treat that override as a test-only build flag.
- Do **not** connect the PC's VBUS to the DUT. Break PC VBUS inside the harness
  and keep the grounds common.
- A first version can be hand-wired from a USB-C receptacle breakout (PC side)
  and a USB-C plug breakout (DUT side), plus 3 resistors and a jumper (select).
  Build a PCB only if it is used repeatedly.

Off-the-shelf alternative:
- For all normal-power tests (S2–S13), use **ChargerLAB KM003C** inline with a
  5 V/3 A PD charger. It logs VBUS V/I and the PD messages; check its PD
  capture feature on receipt.
- Joulescope-class analysers also work but are not needed.

---

## A5 GNSS antenna split and DC-block arrangement (buy)

```mermaid
flowchart LR
    ANT["Active antenna<br/>(TW3742 40 dB, or the TM3000A patch)"] --- C1["coax (record length, VF)"] --- SPL["LDCBS1X2"]
    SPL -->|"J1: DC pass"| TM["TM3000A (5 V antenna bias)"]
    SPL -->|"J2: DC-blocked, 200 Ω load"| DC["(opt.) 6–10 dB pad"] --> DUT["DUT J5<br/>VCC_RF sees an open"]
```

- **Rule:** exactly one DC source (the TM3000A) powers the antenna. The DUT
  VCC_RF is not current-limited and must never be paralleled with another bias
  source.
- **Budget option:**
  - Mini-Circuits ZX10-2-20-S+ (200–2000 MHz) with a BLK-89-S+ DC block on the
    DUT port.
  - Its DC paths are **unverified**, so the TM3000A side must be the only
    DC-connected path. Confirm with a DMM that DC passes from the TM3000A port to
    the antenna port, and that the DUT port has no DC path.
- Splitter loss is about 3.5 dB (assumption, typical for 2-way). Check C/N0 on both receivers.

## A6 UART / probe access

The 24 test pads are 1 mm bare copper with **no ground pads**; ground is on the
SMA shells (`docs/testpoints.md`).

- **Now:** Sensepeek PCBite with 4 × SP10 probes (~$129,
  https://www.tequipment.net/PCBite/series_pcbite-kit/). Typical assignments:
  - TP25 GPS_TX and TP26 GPS_RX to a 3.3 V USB-UART (RX only, never drive);
  - TP13/TP14/TP15 PPS;
  - TP19/TP20 trigger;
  - TP23/TP24 output;
  - TP30 LED_OE_N;
  - TP12 I_MON, read-only and high-impedance (it is the 100 kΩ-filtered ADC node).
- **Later (production test):** a pogo-pin plate.
  - A 2-layer PCB at the carrier outline, located on the four corner holes H2
    (24, 14), H3 (196, 14), H4 (24, 106), H5 (196, 106) with M3 standoffs.
  - P75-class spring probes at the TP coordinates in
    `boards/stratumzero/docs/testpoints.csv`, generated directly from
    that file.
  - A ground spring onto each SMA flange.
  - A 2 × 13 header to a logic analyser or scope breakout.
  - Exclude TP16 CLK_FPGA by default (probe loading of the OCXO clock); give it a
    separate low-capacitance contact if needed.
  - Check the probe height clearance against the module, the OCXO and the OLED
    envelopes before ordering.
