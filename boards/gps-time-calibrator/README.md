# GPS optical time calibrator carrier — revision A, routed prototype

180 × 100 mm carrier for the **ordered module v1**, using the programming carrier's exact mating contacts and pad numbering. The ordered daughterboard and programmer files are unchanged. Connector-first routing is complete with clean native ERC, DRC and schematic parity. See `docs/routing-review.md` and `fab/STATUS.md` for validation scope and prototype bring-up checks.

## Optical display

Four identical rows of sixteen green 1206 LEDs (YLED1206G / C30584801) show bit 15 at the left through bit 0 at the right. Rows update together, without multiplexing. Each LED has its own **470 Ω, 1%, 0805** resistor. Sixteen AO3400A MOSFETs switch the columns through two SN74LVC541 buffers, with individual gate resistors and pulldowns. Each 470 Ω has a 47 pF C0G speed-up capacitor (C132–C195) in parallel, stacked above that LED's 100 nF so every LED unit is a 2 × 2 block (LED over resistor, 47 pF over 100 nF): at turn-on it delivers a burst of charge into the LED's junction capacitance, so the optical edge is set by the switch rather than by 470 Ω × C_j and is the same from LED to LED. 47 pF is a starting value; confirm with a fast photodiode and drop to 33 or 22 pF if the turn-on overshoot matters. Every LED has its own 100 nF bypass beside its resistor (64 identical placements, so all LEDs see the same local supply at turn-on). Each of the four LED_VDD row buses also has a 100 µF X5R 1210 (Murata GRM32ER61A107ME20L) at both ends, C196–C203, so the step when many columns switch at once is supplied locally rather than through the long B.Cu trunk; at 4.7 V each still gives roughly 40–50 µF after DC-bias derating. All discrete resistors, capacitors and inductors are 0805 or larger; exact substitutions are in `docs/passive-parts-0805.json`.

The LED anodes run from their own programmable rail, `LED_VDD`, instead of the switched 5 V. U17 (TPS7A4501 adjustable LDO, fed from `VIN_5V`) makes it, and U18 (MCP4725 12-bit DAC, I²C address 0x60 on the OLED bus, ESP GPIO1/2) steers U17's ADJ node through 43 kΩ. `LED_VDD = 4.67 V − 0.540 × V_DAC`: DAC code 0 gives 4.67 V (about 4.2 mA per LED at Vf 2.7 V), full scale 2.89 V (about 0.4 mA). The DAC powers up at mid-scale (≈3.8 V). Solder jumper SJ1, left of U17, is open by default; bridging it ties `LED_VDD` straight to `VIN_5V`, bypassing U17 and the DAC for fixed full brightness (about 4.0–5.5 mA per LED at 5 V, depending on Vf). Remove the solder to restore adjustable brightness. Dimming by supply voltage is nonlinear and widens the LED-to-LED spread at low settings, since Vf varies 2.4–3.1 V; calibrate optically at the setting you use. The rail leaves U17 on a 0.8 mm F.Cu bus (through C130, SJ1 and C197) to a 0.8 mm F.Cu trunk at x = 127 mm, which also ties in each row's east 100 µF; a 0.8/0.4 mm via at each row drops to that row's 0.8 mm B.Cu bus. Display current is approximately 0.21–0.31 A with all LEDs on at full brightness, depending on LED forward voltage; the LDO dissipates at most ~0.25 W (worst near LED_VDD 3.7 V). Equal resistors reduce electrical mismatch but do not remove optical bin variation; use a common LED lot and measure brightness, supply bounce and optical edge timing on assembled hardware.

## USB power and installation

J3 is USB-C power and native USB data. The daughterboard is always powered from VBUS; the local +3V3_LOGIC rail (U2: OLED, LED buffers, brightness DAC) is in the switched 5 V domain. The ESP32 reads HUSB238 source/contract status over I²C, enables the TPS259531 switched 5 V domain, and independently controls GPS and OCXO regulator enables. The NOR gate is removed. HUSB238 defaults to a 5 V / 3 A request; higher-voltage requests are forbidden because the module, the PD/boot pull-up dividers and the eFuse input are fed directly from VBUS.

The eFuse has a nominal 2.48 A switched-load limit and approximately 12 ms ramp. Its current mirror is filtered to ESP GPIO3 / ADC1_CH2. Module current bypasses this measurement; +3V3_LOGIC is now included in it. Firmware must enforce the source's total budget, sequence the rails, and prevent UART back-powering; this firmware is not implemented here. See [power control, pin mapping and thermal calculations](docs/power-control.md).

There are no BOOT/RUN or RESET switches: the installed module stays in normal run mode using its own strap and EN pullups. Its existing firmware/ROM USB behavior must support the intended recovery procedure; this carrier does not provide a hardware boot override.

The module body extends from x=145 to 165 mm and y=10 to 55 mm, flush with the carrier's top edge. J1/J2 are at (155,24.3) and (155,49.3) mm, retaining 25 mm spacing. H1 is at their midpoint (155,36.8). Retain the programmer's 2.0 mm mounting spacer and frozen connector numbering.

## Right-edge connectors and GNSS

Top to bottom: USB-C J3, input SMA J6, output SMA J7, GPS antenna SMA J5. The SMA connectors are Amphenol 132289 edge-launch parts with approximately 11.43 mm projection beyond the edge and a nominal 1.57 mm (.062-inch) board slot.

Input accepts 0–5 V logic into a TLV3501 comparator referenced to half the 5 V supply, nominally 2.5 V. A 3.3 V Schmitt buffer feeds FPGA, ESP32 and GNSS EXTINT. Output is an AHCT buffer producing 5 V logic into a **high-impedance receiver**, not 5 V into a 50 Ω termination. Neither port should be treated as a protected industrial-voltage input.

MAX-M10S provides UART to ESP GPIO43/44 and PPS to FPGA G0 / ESP GPIO35. Its RF pin 11 connects straight along the top layer to J5, following the original board's topology. The receiver was moved left to accommodate the larger 0805 bias choke and capacitor. The module's VCC_RF output feeds the antenna through 10 Ω and 27 nH; confirm antenna current (50 mA maximum), voltage drop and RF performance. The separate antenna power switch is removed. RESET_N connects to ESP32 GPIO42 (J1.25) through 33 Ω. V_BCKP (pin 6) has its own backup: a user-fitted ML1220 3 V rechargeable lithium cell, plain with no solder tabs (buy the Jauch ML1220, 18 mAh, Digi-Key 1908-ML1220-ND, about $1: https://www.digikey.com/en/products/detail/jauch-quartz/ML1220/26526959; the plain Panasonic ML-1220 variants are obsolete) in a JLC-assembled Q&J CR1220-2 SMD clip (BT1, LCSC C70381), with 1 µF (C128) on the line. It is trickle-charged from +3V3_GPS through a BAS16 (D75) and 3 kΩ (R181). The silicon diode floats the cell near 3.0 V, inside the ML1220's 2.8–3.2 V charge window (the standard ML1220 rating: the Jauch datasheet, `libraries/datasheets/Jauch_ML1220_252290.pdf`, gives no charge voltage, only a 1 mA nominal charge current, well above the ~0.2 mA this 3 kΩ path supplies; insert the cell + side up), and blocks back-feed into the rail when it is off. The module draws 28 µA in hardware backup, so a full cell keeps the RTC, ephemeris and BBR configuration for roughly three weeks of power-off (u-blox asks for at least 4 h for hot starts). The clip also accepts a CR1220 primary cell, which this circuit would try to charge: fit only an ML1220 (the silkscreen says ML1220 ONLY).

## Precision oscillator

Y1 is the manually assembled **Abracon AOC97FAJC-10.0000**, 10 MHz, 3.3 V OCXO. It has a dedicated TPS7A4533 1.5 A linear supply, enabled by GPIO5, local bypassing, and a 33 Ω series clock resistor to J2 pin 32 / FPGA IOB_3B_G6. Allow the specified warmup before precision measurements. This is a concrete replacement for the original project's unpopulated, untested oscillator provision; firmware must be adapted to 10 MHz.

Y1 is separately procured and excluded from the JLCPCB placement/BOM pair. Its local 3D model is an illustrative dimensional envelope, not manufacturer CAD.

## Stackup and release checks

Nominal 1.6 mm, **two-layer** FR4 (JLCPCB standard build, 1 oz copper) is intended, keeping the 1.57 mm SMA slot fit and JLCPCB Economic PCBA eligibility. Assumed for the RF calculation: ~1.53 mm FR4 between F.Cu and B.Cu, Er 4.5. JLCPCB does not offer controlled impedance on two-layer boards, so the feed is a nominal design value only. The GPS feed is a 0.90 mm grounded coplanar line with 0.20 mm gaps to the F.Cu ground pour, GND via fence on both sides, and solid B.Cu ground beneath; the manufacturer coated-coplanar calculator gives 49.9 ohm nominal (see `docs/rf/GPS-FEED.md`). The PCB file is two-layer (converted from four layers; VIN_5V now runs on F.Cu/B.Cu). Confirm the finished stackup, launch and bias tee at fabrication/bring-up. USB data is routed as a nearby pair for the module's full-speed interface.

The intended optical word is in 1/65536-second units (15.258789 µs per LSB). Sub-LSB calibration uses rolling-shutter transitions; the hardware alone does not establish absolute microsecond accuracy. Existing firmware is incomplete. `docs/display-map.json` and `docs/circuit.json` define the current mapping and circuit.

Canonical KiCad files are authoritative. Initial construction scripts are destructive and must not be rerun over incremental layout work. Generated fabrication and assembly outputs correspond to the routed PCB. Assembly orientation approval, power/thermal measurements and RF/optical timing validation remain prototype release checks.

## Schematic presentation

The complete circuit is on one A1 sheet, with dashed functional sections matching the module schematic. Filters, regulator support parts, bias networks and decouplers are connected by wires and conventional supply/ground symbols. The optical display is grouped into four banks of four columns, each showing its four individual resistor/LED branches, MOSFET and bypass pair. The single-page PDF is `docs/calibrator-schematic.pdf`. Regenerate with `tools/hardware/calibrator_schematic.py`; the generator preserves the audited circuit contract and changes PCB schematic paths only.

### Trigger input filter

C75 is 1 nF C0G, 50 V, 2%, 0805 (CCTC TCC0805COG102G500BT,
JLCPCB C5375915), shunting TRIGGER_LIMIT to GND after R8 (1 kohm).
It sits beside U9 IN+, with its ground pad thermally connected to the ground pour.
With R9 = 100 kohm, ideal low-impedance 0–5 V drive and a 2.5 V threshold,
tau is 0.990 us, cutoff is about 161 kHz, and nominal rising/falling threshold
latencies are 0.696/0.676 us (before comparator/translator delay).
These are calculated RC delays, not measured calibration constants. Source impedance,
amplitude, edge slew and component tolerances change them; short pulses can be rejected.
Account for the complete input path when validating absolute trigger timing.

### Date/time OLED

[Display assembly instructions (PDF)](docs/display-mounting.pdf) · [Editable instructions](docs/display-mounting.md)

DS1 is the HS HS96L03W2C03 (LCSC C5248080), a white 0.96-inch 128x64
SSD1315 I2C OLED module. It is manually installed below the daughterboard/OCXO,
with its four-pin edge toward the top of the carrier. Pin order is GND, 3.3V,
SCL, SDA; the default 7-bit I2C address is 0x3C. ESP_GPIO2 (J1.14) is SCL and
ESP_GPIO1 (J1.13) is SDA. These module pins were previously unused on this carrier.
R174/R175 are 4.7k pull-ups to +3V3_LOGIC. C76/C77 provide 100nF/10uF locally.
All support passives are 0805. Do not supply this module or its bus with 5V.

The footprint uses the manufacturer's 27.30 x 27.80 mm outline, a centered
four-pin 2.54 mm header 1.32 mm from its top edge, and a 23.30 x 23.80 mm mounting
hole grid. Use M2 hardware and 3 mm insulating standoffs; the module's holes are
2.5 mm and carrier holes 2.7 mm. Fit straight 0.64 mm square header pins through
the carrier's 1.1 mm plated holes and solder manually. Confirm the received
module/header and mounting hardware before assembly. Keep the region beneath
its body free of added tall components. The STEP is an illustrative envelope,
not a manufacturer model; screen contents are not implemented.

The logic LDO powers the display; reserve 50mA in the power budget (about 85mW
additional dissipation in the 5V-to-3.3V LDO at that allowance). The display is
for human-readable date/time/lock status, not the calibrated optical time code.
Firmware should start with 100kHz I2C, validate actual bus rise time and any
on-module pull-ups, and can blank the OLED during optical measurements if needed.
The LCD/OLED datasheet mixes module and bare-panel voltage tables: follow its
3.3V module drawing and verify the received module at bring-up.

The module-v1 body outline is on F.Fab and grouped in KiCad with J1, J2 and H1.
Its current limits are x145..165, y10..55 mm. Use the group when moving the module
interface: 25 mm connector spacing and the midpoint hole must stay fixed.
`tools/hardware/calibrator_module_boundary.py` regenerates the envelope from J1
and verifies the other two anchors. A KiCad group is an editing aid, not a solver;
moving an individual member after entering/ungrouping it can still break alignment.

### Right-edge connector spacing

USB J3 is centered at y30 mm, trigger input J6 at y50, output J7 at y70,
and GPS antenna J5 at y90: **20 mm between adjacent connector centerlines**.
The right corner mounts remain at (196,14) and (196,106) mm, giving 16 mm
vertical center spacing to the nearest connector. Actual foot/washer/cable
clearance depends on the hardware selected. GPS circuitry moved upward together
with its jack, preserving the straight 9.21 mm antenna feed.

The GPS feed targets 50 ohm on nominal **1.6 mm two-layer FR4**:
0.90 mm width, 0.20 mm coplanar gap, GND via fence, B.Cu ground about 1.53 mm
below. See [the recorded impedance calculations](docs/rf/GPS-FEED.md).

### Display mounting hardware

The OLED uses four Würth 960030010 insulating spacers (3 mm), M2×10 screws,
M2 nuts and insulating washers. See [mounting/assembly notes](docs/display-mounting.md)
and the separate [mechanical BOM](docs/mechanical-bom.csv). This hardware is not
part of the SMT BOM/CPL. The 3D display envelope includes the spacers.

## Display bus update (2026-09-27)

See [display bus reroute](docs/display-bus-reroute.md) for the new FPGA mapping, shared active-low OE control, OCXO G6 verification and current export convention.

Support passives and routing were tidied further; see [passive cleanup review](docs/passive-tidy-review.md) for current validation and outputs.

The FPGA interface and USB VBUS routes were further simplified; see [I/O routing cleanup](docs/io-routing-cleanup.md).

Reference PDFs and page-numbered Markdown extracts are indexed in [the shared datasheet library](../../libraries/datasheets/README.md).

## Connector-side cleanup and PPS indication

D74 above the GPS SMA follows PPS directly through its own 1k resistor; the redundant buffer is removed. See [GPS reference reconciliation](docs/gps-reference-review.md).
USB power is grouped beside J3, trigger stages align with their SMA ports,
and the input damping resistors and PPS fanout now sit beside their drivers.
See [placement and routing review](docs/io-placement-review.md).

## Bring-up access

The carrier has 24 labeled, unpopulated signal/power probe pads outside the module/display envelopes. See [testpoint map](docs/testpoints.md) and [CSV](docs/testpoints.csv). Per-channel LED probe pads are intentionally omitted; use their existing component pads.

## RFC snapshot — ordering deferred

[The RFC v1 snapshot](releases/rfc-v1/README.md) preserves the current review files.
Wait for validation of the ordered module and programming carrier before ordering this board.

## Firmware integration

Start with the [integration and bring-up guide](docs/integration/README.md) for pin assignments, power sequencing, current monitoring, Affogato/OTA integration, M10S command frames, trigger capture and both displays. This is an implementation guide; it does not claim those firmware services are already implemented.
