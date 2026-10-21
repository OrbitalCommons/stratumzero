# Connector-side placement and PPS indicator

Reworked 2026-09-27. Canonical PCB and `circuit.json` preserve these placements;
construction/routing scripts in `tmp/` are historical and must not be replayed.

- USB protection U1 stays immediately behind J3. Logic LDO U2 sits in a row with C3 (output, west) and C2 (input, east)
  directly below the U18 brightness DAC, on the same x 137.5 centreline (moved 2026-10-14; it was above the PD
  sink U11). U2 is turned 180° so its input pins face east: the switched VIN_5V
  line along y 69.2 runs straight on through C2 pin 1 into U2 pin 3, and pin 1 (EN)
  is tied to it at x 139.6. The output leaves pin 5 west through C3 pin 1 straight
  into the x 132 +3V3_LOGIC trunk at y 71.1, with no vias. U17 is fed by the same F.Cu column
  at x 141.9 into the bus under its VIN pins; that F.Cu bus continues west to SJ1 pin 1,
  with C129 standing vertically on it between SJ1 and U17 (ground returns on F.Cu to
  U17 pin 3, plus a stitching via at (131.0, 52.4)). LED_VDD leaves U17 pin 4 on a
  0.8 mm F.Cu bus along y 53.65 through C130, the R182 tap, SJ1 pin 2 and C197 to the
  x 127 trunk via; only the +3V3_LOGIC x 132 trunk ducks to B.Cu (y 48.6 to 54.8) to
  cross the two buses. The trunk then turns onto the y 73.5 +3V3_LOGIC run that
  feeds J8. TP3 stays on the trunk at (130.9, 40.2). The R167/R168 PD I2C pull-ups (VBUS dividers with
  R185/R186) drop from the VBUS line below them (2026-10-14). The eFuse U14 sits
  directly left of U1 (2026-10-11): VBUS arrives on F.Cu from TP1 through its
  input cap C69, and the four 10 uF output caps C60-C63 form a 2x2 block whose
  inner pads share one VIN_5V copper island with two vias to the In2 plane.
  R170, R176/C78 and TP12 sit in a column just below it, so the unfiltered ILM
  route is a few millimetres long; the longer ADC run is after the RC filter.
- U9 and U7 now share a horizontal input-channel axis. R8 feeds U9 directly;
  threshold divider/filter and bypass parts sit above/below the lane. R80/R81
  are beside U7 instead of near the bottom display, removing the long detour.
- U10 output pad, R162 and J7 signal pad share y70. The driver supply bypass
  is above it and its input pulldown sits directly to the left.
- GNSS RF input, controlled-impedance feed and J5 are unchanged. C8/C9 remain directly
  beside the receiver supply pins. R6/R7 now form a neat PPS fanout pair
  immediately left of U6; the GPS-enable pulldown is beside U5. Antenna
  bias resistor R5 now sits directly above the bias filter and is supplied by VCC_RF.
- D74 is a green PPS indicator above J5 at (197,81.7), driven directly through
  R179 1k following the SparkFun reference. U16/C79 and U8/C12 were removed
  in the subsequent [reference reconciliation](gps-reference-review.md).
  GPS reset now connects to GPIO42 through R180 33R.
- The indicator follows TIMEPULSE high, without a pulse stretcher. Configure
  the GNSS timepulse polarity and width for a visible 1Hz flash; no firmware
  changes are included. It is not independently a fix-valid indicator.
- Daughterboard mating connectors, display, compact OCXO thermal region,
  USB connector and all three SMA positions stay fixed. OCXO remains on
  FPGA G6 and PPS on G0. USB data routing is unchanged.

The UART runs now have a few straight sections and 45-degree bends instead
of short staircase segments. Input-to-FPGA copper is 24.04mm versus 59.68mm;
input-to-ESP copper is 45.73mm versus 85.68mm. These are total track lengths,
not timing/skew qualification. Full before/after totals are in
`io-routing-lengths.json`. Every newly drawn track is horizontal, vertical or
45 degrees. Inner-layer transitions avoid existing power/control routes.

Validation: native DRC, ERC and schematic parity; native drill-to-pad audit;
16-channel buffer/module mapping and OCXO G6 audit; visual schematic, top 3D,
pad-exit and local routing review. Broader heuristic findings are recorded
separately in `io-quality-summary.json`; they are not a production signoff.
Existing thermal, USB power-budget, RF and optical timing bring-up gates remain.

## Broader quality results

The earlier placement pass reported 53 heuristic errors, 4,750 warnings and 33 informational findings. See `gps-reference-quality-summary.json` for the latest counts.
The seven missing-bypass findings misidentify signal pins or VCC_RF
output; antenna bias filtering remains C10 after its series feed resistor.
Three heuristic via-in-pad reports name R175/J7, while the independent native
rotated-pad geometry check finds no drill intrusion (including both connector
sides). Existing optical row/bit legends account for 26 forbidden-text flags.
The native silkscreen checks pass; generic text/copper checks use different
geometry/thresholds and retain their earlier findings. The USB skew heuristic
applies its high-speed threshold to the unchanged full-speed USB pair.
Thousands of all-to-all bypass-distance comparisons are not actual component
to-supply pairings. These findings are retained transparently; thermal and
timing tests are still required on the prototype.
