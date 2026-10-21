# StratumZero reference fixture (ZED-F9T)

Bench calibration fixture for StratumZero. It merges the A1 REF-DIST and A2 photodiode
adapters ([validation/adapter-boards.md](../../validation/adapter-boards.md)) around a
u-blox ZED-F9T dual-band timing receiver. The ZED-F9T is the primary time reference of
[calibration-strategy.md](../../validation/calibration-strategy.md) §3.

The board provides four things:

- **Reference PPS.** ZED-F9T TIMEPULSE (5 ns 1σ absolute, ±4 ns jitter) is buffered to
  three 5 V outputs (TICC channel A, StratumZero TRIG IN, scope) and drives a reference LED.
- **10 MHz.** It buffers an external 10 MHz (TM3000A) to the TICC reference input and to
  an auxiliary output. ZED-F9T TIMEPULSE2 is also brought out, as a 10 MHz monitor.
- **Optical edges.** A fast photodiode feeds a TLV3501 comparator. The threshold comes
  from a PC-set DAC. Outputs go to TICC channel B, to StratumZero TRIG IN, and to the
  ZED-F9T EXTINT time-mark input.
- **One USB-C cable.** It powers the board and carries the PC link (MCP2221A: UART to
  the ZED-F9T, I2C to the DAC and the receiver's DDC port).

**Status: schematic only (revision A draft). There is no PCB layout yet.** ERC is clean.
The netlist matches the design-intent list in `tools/hardware/reffix/expect.py` exactly.
Nothing here has been built or measured.

| File | Contents |
|---|---|
| `reffix.kicad_pro`, `reffix.kicad_sch` | KiCad 10 project and single-sheet A2 schematic |
| `reffix-schematic.pdf` | Schematic export |
| `RefFix.kicad_sym` | Project symbols: ZED-F9T-10B, USB-C (CC pins on the bottom edge), 74AHCT1G125 (/OE on the bottom edge), coax connector, VDD-style +3V3/+5V power symbols |
| `RefFix.pretty/` | Amphenol 132289 edge SMA, the same footprint as the StratumZero board (3D model points to the KiCad library) |
| `sym-lib-table`, `fp-lib-table` | Project library tables (`${KIPRJMOD}`) |
| `../../tools/hardware/reffix/` | Generator, symbol builders, netlist intent list and checks |

![Schematic overview](reffix-schematic.png)

## Block diagram

```mermaid
flowchart LR
    USB["J1 USB-C<br/>5 V sink + USB FS"] --> LDO["U2 AP2112K-3.3"]
    USB --> BR["U3 MCP2221A<br/>USB-UART + I2C host"]
    ANT["J2 ANT<br/>L1/L5 antenna"] --> F9T["U5 ZED-F9T-10B"]
    BR <-->|"UART1"| F9T
    BR -->|"I2C"| DAC["U4 MCP4725<br/>0x60"]
    BR -->|"I2C (DDC 0x42)"| F9T
    BR -.->|"GP2, JP1"| RST["Q1 to RESET_N"]
    F9T -->|"TIMEPULSE 1 PPS"| S1["U6 LVC1G17 3.3 V"]
    S1 --> A1["U7 AHCT 5 V"] --> J3["J3 PPS_TICC_A"]
    S1 --> A2["U8 AHCT 5 V"] --> J4["J4 PPS_DUT"]
    S1 --> A3["U9 AHCT 5 V"] --> J5["J5 PPS_AUX"]
    S1 --> A4["U10 AHCT 5 V"] --> LED["D3 reference LED<br/>+ D4 PPS status"]
    F9T -->|"TIMEPULSE2 10 MHz"| A5["U11 AHCT 5 V"] --> J6["J6 10M_GNSS"]
    IN10["J7 10M_IN<br/>TM3000A"] --> B1["U12 LVC1G17"] --> PAD["6 dB pi-pad footprint"] --> J8["J8 TICC_REF"]
    IN10 --> B2["U13 LVC1G17"] --> J9["J9 10M_AUX"]
    PD["J10 PD_IN<br/>DET10A2"] --> CMP["U17 TLV3501<br/>5 V, ~23 mV hysteresis"]
    DAC -->|"56k/10k, 0-0.5 V"| CMP
    CMP --> C1["U14 AHCT 5 V"] --> J11["J11 PD_TICC_B"]
    CMP --> C2["U15 AHCT 5 V"] --> J12["J12 PD_DUT"]
    CMP --> C3["U16 LVC1G17 3.3 V"] -->|"EXTINT"| F9T
```

## Connectors

All SMAs are Amphenol 132289 edge-launch jacks, the same part and footprint as
StratumZero J5–J7. Every 5 V output is a 5 V CMOS edge (SN74AHCT1G125) with a 33 Ω
series resistor at the driver. The resistor back-terminates the coax for a
**high-impedance load** (1 MΩ scope, TICC inputs, StratumZero J6). Do not load these
outputs with 50 Ω, as [test-plan.md](../../validation/test-plan.md) §2 also says.

| Ref | Signal | Direction / level | Impedance | Intended instrument |
|---|---|---|---|---|
| J1 | USB-C | 5 V sink (Rd 5.1 kΩ on CC1/CC2), USB 2.0 FS data | 90 Ω diff. | PC: MCP2221A CDC serial port (ZED-F9T UART1) + HID I2C |
| J2 | ANT | RF in, L1 + L5/E5a/B2a; optional 3.3 V bias via JP2 | 50 Ω | Multi-band (L1/L5) timing antenna, or a splitter port |
| J3 | PPS_TICC_A | out, 5 V CMOS, 1 PPS rising edge = second | 33 Ω series | TAPR TICC channel A (reference) |
| J4 | PPS_DUT | out, 5 V CMOS | 33 Ω series | StratumZero J6 TRIG IN (§4.2 step 3) |
| J5 | PPS_AUX | out, 5 V CMOS | 33 Ω series | Oscilloscope / spare |
| J6 | 10M_GNSS | out, 5 V CMOS, TIMEPULSE2 configured to 10 MHz | 33 Ω series | Monitoring only (see the jitter note below) |
| J7 | 10M_IN | in, 3.3 V CMOS (logic, not sine); 49.9 Ω termination R19 DNP | high-Z (50 Ω if R19 fitted) | TM3000A 10 MHz (SMB-to-SMA cable) |
| J8 | TICC_REF | out, 3.3 V CMOS; 6 dB π-pad footprint (R21/R22/R23) | 33 Ω series | TAPR TICC 10 MHz reference input |
| J9 | 10M_AUX | out, 3.3 V CMOS | 33 Ω series | Scope / counter external reference |
| J10 | PD_IN | in, analog photodiode voltage, 0 to ~5 V max | 50 Ω (R25 fitted) | Thorlabs DET10A2 (50 Ω output; DET36A2 also works) |
| J11 | PD_TICC_B | out, 5 V CMOS comparator edge | 33 Ω series | TAPR TICC channel B |
| J12 | PD_DUT | out, 5 V CMOS comparator edge | 33 Ω series | StratumZero J6 TRIG IN (optical loop-back) |

**10M_GNSS jitter.** TIMEPULSE2 at 10 MHz is synthesised on the receiver's clock grid. It
carries the receiver's ±4 ns time-pulse jitter, and its phase steps as the receiver
disciplines. It is a monitor. **For the TICC reference use the TM3000A 10 MHz** through
J7 → J8, as calibration-strategy.md §3 already specifies.

Test points: TP1 +5V, TP2 +3V3, TP3/TP4 GND, TP5 PPS_3V3 (star node), TP6 10M_REF,
TP7 PD_CMP (comparator output), TP8 THRESH, TP9 RESET_N, TP10 SAFEBOOT_N.

## Use in the calibration plan

The bench setup is the one in calibration-strategy.md §3 and §4.2: shared antenna,
TICC referenced to the TM3000A 10 MHz, unit warmed up ≥ 30 min.

| §4.2 step | Fixture connections |
|---|---|
| 1. Receiver + cable bias | J3 → TICC chA. StratumZero PPS (TP13) → TICC chB. Log UBX-TIM-TP `qErr` from the ZED-F9T over J1. |
| 2. OCXO frequency / ADEV | TM3000A 10 MHz → J7. J8 → TICC REF. J9 → scope reference if needed. |
| 3. Trigger-in delay | J3 → TICC chA and J4 → StratumZero J6 TRIG IN. Both copies come from the same Schmitt node (TP5). The AHCT outputs differ by part-to-part delay only. Measure J3 vs J4 once on a scope and record it. |
| 4. Trigger-out delay | StratumZero J7 → TICC chB, J3 → TICC chA. |
| 5. LED delay and rise, per column (§4.4) | Photodiode on one column → J10. J11 → TICC chB, J3 → TICC chA. Step the threshold over 10…90 % of the detector's steady-state level from the PC (MCP4725 over the MCP2221A HID I2C); about 100 edges per step. The fixture-only alternative uses J10 → U16 → ZED-F9T EXTINT. UBX-TIM-TM2 then gives the light edge in UTC with 8 ns resolution (last rising and falling edge per epoch). |
| 6. Camera self-check | D3 is the reference LED. It is the same YLED1206G, 470 Ω 1 % and 47 pF speed-up network as a StratumZero display cell, lit for the high half of the PPS. A camera strobe output can go into J10 (with R25 removed) to time-stamp exposures via EXTINT. |

**Comparator delay calibration (§4.4 "expected budget").** Measure the J10 → J11 delay
once. Drive J10 from J5 (5 V edge, R25 fitted), or swap the photodiode for a fast LED
driven from J5. Record the result at the thresholds you use. The TLV3501 delay depends on
overdrive (4.5 ns typical at 100 mV).

## Circuit notes

### Power (J1, U1, U2)

- USB-C 5 V sink only. R1/R2 (5.1 kΩ) on CC1/CC2 request default USB power (500 mA).
  U1 (USBLC6-2SC6) protects D+/D−.
- VBUS is the +5V rail. It supplies the seven SN74AHCT1G125 buffers and the TLV3501.
- U2 AP2112K-3.3 supplies the ZED-F9T, the four SN74LVC1G17, the MCP2221A and the MCP4725.
  The 3.3 V load is about 150–200 mA (ZED-F9T 85–90 mA, active antenna 5–50 mA, rest
  < 30 mA). U2 then dissipates ≈ 0.3 W; at 184 °C/W (SOT-25, data sheet) the junction
  rise is ≈ 55 °C. Keep U2 away from the receiver in layout.
- The integration manual (UBX-21040375 §4.2.3) asks for a low-noise LDO with no inductor
  or ferrite between the LDO and VCC. C1/C2 (10 µF) follow its Figure 32. C8/C9/C10
  (10 µF, 1 µF, 100 nF) sit at the module VCC pins (§4.8.1: 1 µF next to VCC).

### GNSS (U5 ZED-F9T-10B)

- **Bands.** The ZED-F9T-10B is the **L1 + L5/E5a/B2a** variant. Its default GNSS
  configuration is GPS L1C/A, Galileo E1+E5a, BeiDou B1I+B2a, QZSS L1C/A+L5 (integration
  manual §3.1.2). The L1/L2/E5b variant is the ZED-F9T-00B. Both variants share the
  footprint and pinout (integration manual Table 33), so this schematic takes either.
  **Choose the module to match the antenna.**
- **Antenna input** (integration manual §4.4.1.3 Figure 38, §4.4.2 Figure 39, §4.5.1):
  - D2 PESD0402-140 is the RF ESD protection at the connector (§4.8.4 makes RF ESD
    protection mandatory).
  - L1 is the bias-tee choke, Murata LQG15HS47NJ02. It is the inductor that §4.4.1
    specifies, with > 500 Ω across 1–1.8 GHz (Figure 35).
  - C11 (100 nF) decouples the bias node. RF_IN is DC-blocked inside the module.
- **Antenna bias and supervisor.** VCC_RF → Q2 (AO3401A P-FET) → R8 (10 Ω) → JP2 → L1.
  - R8 is the 10 Ω current limit the manual specifies. Short-circuit current is
    ≈ 3.3 V / (10 Ω + 0.7 Ω choke + 1.2 Ω internal) ≈ 0.28 A, within the 300 mA VCC_RF
    absolute maximum. That still dissipates ≈ 0.8 W in R8 (1206, 0.25 W), so **enable
    short detection with automatic power-down**: CFG-HW-ANT_CFG_VOLTCTRL = 1,
    CFG-HW-ANT_CFG_SHORTDET = 1, CFG-HW-ANT_CFG_PWRDOWN = 1 (and RECOVER if wanted).
  - R10 (1 kΩ) feeds ANT_SHORT_N from the module side of JP2, so the pin never sees an
    external DC source.
  - ANT_OFF drives the Q2 gate directly, as allowed when VCC_RF is the bias source
    (§4.4.2 note). R9 (100 kΩ) pulls the gate low, so the antenna is powered by default;
    ANT_OFF high switches it off.
  - Open-circuit detection (ANT_DETECT) needs a current-sense comparator and is not
    fitted. The pin is left open, which the receiver reports as "antenna OK".
- **JP2 (ANT BIAS)** is a 2-pin header, open by default. Fit the shunt only when this
  fixture is the single DC source on the antenna. With the A5 splitter and the TM3000A
  biasing the antenna, leave JP2 open (adapter-boards.md A5: one DC source per antenna).
- **V_BCKP** is tied to VCC; this is the manual's instruction when no backup supply
  exists (§4.2.2). With no backup cell, the receiver starts cold at every power-up. A
  timing survey-in must be repeated, or a fixed position stored in flash
  (CFG-TMODE-*).
- **USB** is unused: V_USB is tied to GND and USB_DM/USB_DP are left open (§4.3).
- **D_SEL** is open, which selects UART1 + I2C (§3.6.1).
- **RESET_N** goes to TP9 and to Q1. **SAFEBOOT_N** goes to TP10 only (§3.6.3 asks
  for a test point).
- **TIMEPULSE2 / SAFEBOOT_N.** TIMEPULSE2 shares an internal PIO with SAFEBOOT_N
  through 1 kΩ. Nothing on J6's path pulls it at reset: R12 → AHCT input only (§3.6.4).
- **TIMEPULSE** → R11 33 Ω → U6. **EXTINT** ← R32 33 Ω ← U16 at 3.3 V. Every PIO swing
  stays within 0 to VCC, as the data sheet requires (Vin ≤ VCC). The 5 V comparator
  output never reaches the module directly.
- **Required configuration.** Set this once and save to flash (UBX-CFG-VALSET to the
  RAM, BBR and flash layers):
  - CFG-TP-* for TP1 = 1 Hz, rising edge on the top of the second, pulse length e.g.
    100 ms; optionally "only when locked".
  - TP2 = 10 MHz, 50 % duty, locked to GNSS.
  - The antenna items above.
  - Enable UBX-TIM-TP and UBX-TIM-TM2 on UART1.

### USB bridge and DAC (U3, U4)

- U3 MCP2221A runs at VDD = 3.3 V with VUSB tied to VDD. That is the data sheet's
  3.3 V configuration (§1.6.2.3); it keeps UART and I2C at the receiver's 3.3 V levels.
  C4 = 100 nF on VDD, C5 = 470 nF on VUSB (data sheet: 0.22–0.47 µF). R4 = 10 kΩ RST
  pull-up (§1.11.2).
- The UART goes to the ZED-F9T UART1 (default 38400 Bd). The I2C bus carries the
  ZED-F9T DDC (0x42) and the MCP4725 (0x60). R5/R6 are 3 kΩ pull-ups, the value from
  integration manual §4.9.1.
- **GP2 → JP1 → Q1 → RESET_N.** JP1 is open by default. The factory function of GP2 is
  USBCFG: low until USB enumeration, then high. Through Q1 that would hold the receiver
  in reset with any host connected. First use the Microchip MCP2221 utility to set GP2
  = GPIO output, power-up value 0. Then close JP1. Driving GP2 high for ≥ 100 ms forces
  a cold start (integration manual §3.6.2). GP0, GP1 and GP3 are unused (factory LED
  functions; no LEDs fitted).

### PPS distribution (A1)

- TIMEPULSE → U6 SN74LVC1G17. U6 is a 3.3 V Schmitt buffer that squares the edge and
  isolates the module pin. Its output (TP5) is a star node feeding U7–U10, four
  SN74AHCT1G125 at 5 V. Their TTL-level inputs take 3.3 V logic directly. /OE is tied low.
- U7–U9 → 33 Ω → J3, J4, J5. Route the four AHCT inputs from TP5 with equal length.
- U10 drives the reference LED D3 (YLED1206G, the StratumZero display LED) through R16
  470 Ω 1 % ∥ C17 47 pF: the same resistor and speed-up capacitor as each display cell.
  Its optical edge is therefore comparable to the DUT's. The circuit differs from the
  display in one way: this LED is driven by an AHCT output, while the DUT uses a
  low-side AO3400A. Calibrate D3's optical delay once with the photodiode before using
  it as a camera reference.
- D4 (0805 green, R17 1 kΩ) on the same buffer is the visible PPS status LED. U10 then
  sources ≈ 4 mA + 2.2 mA, inside its 8 mA rating.

### 10 MHz

- **GNSS 10 MHz.** TIMEPULSE2 → R12 → U11 (AHCT, 5 V) → R18 → J6.
- **External 10 MHz.** J7 → U12/U13 (SN74LVC1G17, 3.3 V; the Schmitt input tolerates
  5.5 V). Two buffers, so a fault on one output does not disturb the other.
  - U12 → R20 33 Ω → 6 dB π-pad (R21/R23 150 Ω shunts DNP, R22 0 Ω) → J8. Default: a
    3.3 V CMOS edge for a high-impedance REF input.
  - For a 50 Ω REF input: change R20 to 75 Ω, which keeps U12 within its 24 mA rating.
    Then fit R21 = R23 = 150 Ω and R22 = 37.4 Ω for ≈ +1.5 dBm at the fundamental.
    Without the pad the level is ≈ +7.5 dBm.
  - U13 → R24 → J9.
- The input is DC-coupled 3.3 V logic, which is what the TM3000A outputs. A sine
  reference would need AC coupling and a bias network, which are not provided. Fit R19
  (49.9 Ω) only if the source expects a 50 Ω load.

### Photodiode comparator (A2)

- **Input.** J10 → R25 49.9 Ω termination (fitted) → R26 49.9 Ω series → TLV3501 +IN.
  - R25 terminates the DET10A2's 50 Ω output and cable at the far end; this keeps its
    1 ns edge.
  - R26 limits the input current if the signal exceeds the 5 V supply (TLV3501 data
    sheet §7.3.2).
  - Keep the signal ≤ 5 V. If R25 is removed and the source can reach 10 V, R26 alone
    does not hold the input current below 10 mA.
- **Threshold.** MCP4725 (12 bit, VDD = 3.3 V reference) → R28 56 kΩ / R29 10 kΩ →
  V_TH = V_DAC × 10/66 = **0 … 0.500 V, 0.122 mV per LSB**.
  - C23 (100 nF) filters the node: τ = 8.5 kΩ × 100 nF = 0.85 ms, so the threshold
    settles to 12 bits in ≈ 7 ms.
  - The MCP4725 EEPROM holds the power-up threshold, so the board works without a host.
  - **Why 0–0.5 V.** One StratumZero LED (≈ 4 mA) seen by a DET10A2 through a small
    aperture into 50 Ω is expected (estimate, not measured) to give tens to a few
    hundred mV. A 0.5 V full scale keeps all 4096 DAC steps over that range, so the
    10–90 % sweep gets 0.12 mV steps; a 0–3.3 V range would waste 85 % of the codes.
    If the measured signal is larger, change R28/R29 (open item 5).
  - **Offset.** The low end is limited by the TLV3501 offset (±6.5 mV max): sweep the
    threshold with the detector dark to find the true zero.
  - A trimmer alternative was not added: the DAC's EEPROM gives a host-free default,
    and TP8 allows an external voltage to be checked.
- **Hysteresis** (TLV3501 data sheet §8.1.1, Figure 17 topology). R27 22 kΩ from OUT to
  +IN adds 5 V × 75 Ω / 22 kΩ ≈ 17 mV to the internal 6 mV, ≈ 23 mV total (≈ 29 mV
  with R25 removed). The 75 Ω is the source (50 Ω ∥ 49.9 Ω) plus R26.
  - The rising-edge trip point stays at V_TH × (1 + 75/22 k) ≈ V_TH, so the threshold
    sweep is not distorted. The hysteresis only moves the falling-edge trip point, and
    the falling-edge sweep must account for it.
  - When the output switches, the feedback kicks the input coax by about 6 mV after
    the edge.
- **Fan-out.** TLV3501 output (TP7, 5 V) → U14/U15 (AHCT) → 33 Ω → J11/J12, and →
  U16 (LVC1G17 at 3.3 V; 5.5 V-tolerant input) → R32 → ZED-F9T EXTINT. SHDN is tied
  low (always on). C21/C22 (100 nF + 4.7 µF) follow data sheet Figure 16
  (0.1 µF + 2.2 µF).

## Bill of materials

LCSC numbers below were checked against LCSC part pages on 2026-10-20. "Stock 0" means
the part exists at LCSC but must come from elsewhere: the ZED-F9T-10B (C5843249) from a
u-blox distributor, and the Amphenol 132289 (C3172723) from Digi-Key, as for StratumZero.
The MCP2221AT-I/SL had 229 in stock. All other parts were in stock. Passives are 0805
except L1 and D2. Those two are the 0402 parts the u-blox integration manual names for
the RF input; no 0805 equivalent with the required > 500 Ω impedance across 1–1.8 GHz was
verified. R8 is a 1206 for dissipation.

| Refs | Qty | Value | MPN | Manufacturer | LCSC | Footprint |
|---|---|---|---|---|---|---|
| C1, C2, C7, C8 | 4 | 10uF | CL21A106KAYNNNE | Samsung | C15850 | C_0805_2012Metric |
| C3, C4, C6, C10, C11, C12, C13, C14, C15, C16, C18, C19, C20, C21, C23, C24, C25, C26 | 18 | 100nF | CL21B104KBCNNNC | Samsung | C1711 | C_0805_2012Metric |
| C5 | 1 | 470nF | CC0805KKX7R9BB474 | YAGEO | C106843 | C_0805_2012Metric |
| C9 | 1 | 1uF | CC0805KKX7R8BB105 | YAGEO | C91186 | C_0805_2012Metric |
| C17 | 1 | 47pF C0G | CL21C470JBANNNC | Samsung | C14857 | C_0805_2012Metric |
| C22 | 1 | 4.7uF | CL21A475KAQNNNE | Samsung | C1779 | C_0805_2012Metric |
| D1, D4 | 2 | KT-0805G | KT-0805G | Hubei KENTO | C2297 | LED_0805_2012Metric |
| D2 | 1 | PESD0402-140 | PESD0402-140 | Littelfuse | C10662 | D_0402_1005Metric |
| D3 | 1 | YLED1206G | YLED1206G | YONGYUTAI | C30584801 | LED_1206_3216Metric |
| H1, H2, H3, H4 | 4 | M3 | - | - | - | MountingHole_3.2mm_M3 |
| J1 | 1 | USB-C | TYPE-C-31-M-12 | HRO | C165948 | USB_C_Receptacle_HRO_TYPE-C-31-M-12 |
| J2–J12 | 11 | SMA edge jack | 132289 | Amphenol RF | C3172723 | SMA_Amphenol_132289_EdgeMount |
| JP1 | 1 | RST EN | solder jumper | - | - | SolderJumper-2_P1.3mm_Open_RoundedPad1.0x1.5mm |
| JP2 | 1 | ANT BIAS | PZ254V-11-02P (+ 2.54 mm shunt) | XFCN | C492401 | PinHeader_1x02_P2.54mm_Vertical |
| L1 | 1 | 47nH | LQG15HS47NJ02D | Murata | C97998 | L_0402_1005Metric |
| Q1 | 1 | AO3400A | AO3400A | AOS | C20917 | SOT-23 |
| Q2 | 1 | AO3401A | AO3401A | AOS | C15127 | SOT-23 |
| R1, R2 | 2 | 5.1k | 0805W8F5101T5E | UNI-ROYAL | C27834 | R_0805_2012Metric |
| R3, R10, R17 | 3 | 1k | 0805W8F1001T5E | UNI-ROYAL | C17513 | R_0805_2012Metric |
| R4, R29 | 2 | 10k | 0805W8F1002T5E | UNI-ROYAL | C17414 | R_0805_2012Metric |
| R5, R6 | 2 | 3k | 0805W8F3001T5E | UNI-ROYAL | C17661 | R_0805_2012Metric |
| R7, R9 | 2 | 100k | RC0805FR-07100KL | YAGEO | C96346 | R_0805_2012Metric |
| R8 | 1 | 10R 0.25 W | 1206W4F100JT5E | UNI-ROYAL | C17903 | R_1206_3216Metric |
| R11, R12, R13, R14, R15, R18, R20, R24, R30, R31, R32 | 11 | 33R | 0805W8F330JT5E | UNI-ROYAL | C17634 | R_0805_2012Metric |
| R16 | 1 | 470R 1% | 0805W8F4700T5E | UNI-ROYAL | C17710 | R_0805_2012Metric |
| R19 | 1 | 49.9R (DNP) | 0805W8F499JT5E | UNI-ROYAL | C17720 | R_0805_2012Metric |
| R21, R23 | 2 | 150R (DNP) | 0805W8F1500T5E | UNI-ROYAL | C17471 | R_0805_2012Metric |
| R22 | 1 | 0R (37.4R for the pad: CR0805-FX-37R4ELF, C204458) | 0805W8F0000T5E | UNI-ROYAL | C17477 | R_0805_2012Metric |
| R25, R26 | 2 | 49.9R | 0805W8F499JT5E | UNI-ROYAL | C17720 | R_0805_2012Metric |
| R27 | 1 | 22k | 0805W8F2202T5E | UNI-ROYAL | C17560 | R_0805_2012Metric |
| R28 | 1 | 56k | 0805W8F5602T5E | UNI-ROYAL | C17756 | R_0805_2012Metric |
| TP1–TP10 | 10 | test pad | - | - | - | TestPoint_Pad_D1.5mm |
| U1 | 1 | USBLC6-2SC6 | USBLC6-2SC6 | ST | C7519 | SOT-23-6 |
| U2 | 1 | AP2112K-3.3 | AP2112K-3.3TRG1 | Diodes Inc. | C51118 | SOT-23-5 |
| U3 | 1 | MCP2221A | MCP2221AT-I/SL | Microchip | C626750 | SOIC-14_3.9x8.7mm_P1.27mm |
| U4 | 1 | MCP4725A0 | MCP4725A0T-E/CH | Microchip | C144198 | SOT-23-6 |
| U5 | 1 | ZED-F9T-10B | ZED-F9T-10B | u-blox | C5843249 | RF_GPS:ublox_ZED |
| U6, U12, U13, U16 | 4 | SN74LVC1G17 | SN74LVC1G17DBVR | TI | C7836 | SOT-23-5 |
| U7, U8, U9, U10, U11, U14, U15 | 7 | SN74AHCT1G125 | SN74AHCT1G125DBVR | TI | C7484 | SOT-23-5 |
| U17 | 1 | TLV3501 | TLV3501AIDBVR | TI | C193413 | SOT-23-6 |

Datasheets are in [libraries/datasheets](../../libraries/datasheets/README.md). This board
added the ZED-F9T-10B data sheet, the ZED-F9T integration manual, MCP2221A, MCP4725,
SN74LVC1G17 and the SparkFun ZED-F9T timing-breakout schematic used as a cross-check.

## Liberties and open items

Liberties and deviations from the brief:

1. **ZED-F9T-10B bands.** The brief said "L1/L2/E5b". That is the ZED-F9T-00B. The -10B
   receives **L1 + L5/E5a/B2a** (data sheet UBX-20033635, integration manual §3.1.2).
   The module was kept, and the schematic is pin-identical for the -00B.
   - The antenna must match the module. The Calian TW3742 listed in
     [master-clock.md](../../validation/master-clock.md) is an **L1-only** antenna, so
     dual-band operation (and the 5 ns figure) needs a different antenna either way.
   - The splitter must also pass the second band.
2. **Reference LED.** The brief asked for a "green 0805, same class as StratumZero's
   display LEDs". The StratumZero display LEDs are **YLED1206G (1206)**, so D3 uses that
   exact part, with the display's 470 Ω 1 % ∥ 47 pF network driven from an AHCT buffer.
   A separate 0805 green (D4, KT-0805G as on StratumZero) is the PPS status LED.
3. **Antenna supervisor is partial.**
   - Implemented: ANT_OFF switching (Q2, default on through R9) and short detection
     (ANT_SHORT_N through R10).
   - Not implemented: ANT_DETECT (open detection). It needs the current-sense
     comparator of integration-manual Figure 39.
   - Added: JP2, a bias-enable header, so the fixture can share an antenna whose bias
     comes from the TM3000A.
4. **RF parts are 0402** (L1 LQG15HS47NJ02, D2 PESD0402-140): the manual's named bias
   choke and SparkFun's ESD part. The brief allowed 0603 for F9T layout; these are one
   size smaller.
5. **RESET_N control.** It goes through a FET (Q1) and solder jumper JP1, open by
   default, because of the MCP2221A's factory GP2 = USBCFG behaviour. GP2 must be
   reconfigured once (see above).
6. **I2C.** R5/R6 are 3 kΩ, per the integration manual. The manual's optional 68 pF EMI
   capacitors on SDA/SCL are not drawn. Add them in layout if the bus radiates near the
   antenna input.
7. **No backup cell**, as briefed: V_BCKP is tied to VCC, so the receiver cold-starts
   and must re-survey or load a fixed position.
8. **10 MHz buffering.** Two SN74LVC1G17 in parallel, one per output (as in A1), rather
   than one buffer driving both. The TICC_REF pad and R22 are fitted as 0 Ω/DNP for a
   high-impedance input.
9. **No trimmer** for the threshold. Rationale: MCP4725 EEPROM default + TP8.
10. **Q2/Q1, ESD part, LDO thermal and all passive values** were chosen here from the
    data sheets cited above.

Open items:

1. **No PCB yet.** Layout must follow integration manual §4.7: 50 Ω grounded-CPW RF
   feed, solid ground under the module, keep U2 and the 5 V buffers away from the
   module, and give the PPS star and the outputs equal lengths. Then run DRC, `kct lint`
   and the review checklist.
2. **Antenna and splitter for L1/L5** (or switch to the ZED-F9T-00B with an L1/L2
   antenna). Confirm the splitter's DC paths so only one bias source is ever connected.
3. **TICC reference input.** Confirm its impedance and level: TAPR quotes "nominally
   +3 dBm" (test-plan.md). Then set R20 and the pad (R21/R22/R23) accordingly.
4. **Calibrate the fixed delays once**, all ns-scale and amplitude-dependent:
   - U6 + AHCT path skew between J3/J4/J5;
   - the photodiode → J11 delay vs threshold;
   - D3's optical delay.
5. **Verify the threshold range** against the actual DET10A2 signal from a StratumZero
   LED. Change R28/R29 if the useful signal turns out to be much smaller or larger than
   0.5 V.
6. **Firmware/host scripts** are not written: the MCP2221A GP2 configuration, MCP4725
   threshold sweep, and ZED-F9T configuration (CFG-TP, CFG-HW-ANT, TIM-TP/TIM-TM2
   logging).
7. **ESD.** The SMA inputs other than the antenna (J7, J10) rely on the logic and
   comparator inputs' own ESD diodes. Consider adding low-capacitance TVS footprints at
   layout.

## Regenerating and checking

```sh
python3 tools/hardware/reffix/reffix_schematic.py   # writes the board files, upgrades to KiCad 10 format,
                                                   # checks the netlist against expect.py, runs ERC, exports the PDF
kicadmium erc --json --cwd . --project reference-fixture
```

The generator is destructive: it rebuilds `reffix.kicad_sch` from the script. Port hand
edits made in Eeschema back into `tools/hardware/reffix/reffix_schematic.py` (and
`expect.py` for connectivity changes) before re-running it.
