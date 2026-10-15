# Submitted for manufacture 2026-10-14

These outputs (`jlcpcb/calibrator-jlcpcb.zip`, `jlcpcb/BOM_calibrator.csv`,
`jlcpcb/CPL_calibrator.csv`) were sent to JLCPCB: 2-layer 1.6 mm FR-4, 1 oz,
ENIG, Economic PCBA, top side only. Produced by `tools/hardware/calibrator_export.py`
(native DRC 0 / unconnected 0 / parity 0; quality at its 53-error baseline;
kct lint 0 open). The plugin's `checks/drc.json` lists 199 `lib_footprint_issues`
warnings: an artifact of kicadmium's scratch-copy DRC omitting the project
fp-lib-table, not a board finding.

JLCPCB placement corrections are per-part `JLCPCB Rotation Offset` fields:
D75 180, U17 180, U18 -90 (90 deg clockwise), plus the legacy table (U15 etc.).
Confirm BT1 (+ contact block toward -X) in the placement preview.
Hand assembly: Y1 (OCXO), J8 (OLED header), DS1 (OLED), ML1220 cell in BT1
(ML1220 only; never a primary CR1220). Cell: Jauch ML1220, Digi-Key 1908-ML1220-ND
(https://www.digikey.com/en/products/detail/jauch-quartz/ML1220/26526959).

As ordered, J5/J6/J7 (Amphenol 132289 edge SMAs, LCSC C3172723) were removed
from the JLC assembly to stay within Economic PCBA, so they are hand-soldered
(top centre pin + top and bottom ground legs). The sources now mark them
Assembly=Manual; the BOM/CPL in this directory are the files as uploaded
(they still list J5-J7) and were not regenerated.

Post-order review (2026-10-14, calculated, not measured):
- Pins: all carrier -> J1/J2 -> v1 module (ESP32-S2FH4, iCE40UP5K-SG48) chains
  verified; ESP GPIO35 = PPS (J1.28), GPIO40 = trigger in (J1.21), GPIO42 =
  GPS RESET_N (J1.25). docs/integration/README.md pin table corrected.
- Power: closes on an accepted 5 V / 3 A PD contract (worst ~1.6 A on VBUS,
  ~1.26 A through the eFuse vs 2.29 A min limit). Does not close below 3 A:
  on 1.5 A warm the OCXO before lighting the display; on <=0.9 A no OCXO.
Bring-up cautions:
- Hand-solder the B.Cu ground legs of the edge SMAs J5/J6/J7 (top-side PCBA only).
- U15 dissipates ~1.2-1.4 W during OCXO warm-up: measure its temperature at
  warm ambient before trusting it.
- GPIO43 (UART0 TX) idles high into the unpowered GPS RXD at boot (no series
  resistor): move console to USB / quiet ROM logging; rework a series R if needed.
- Keep FPGA LED_OE_N (IOT_44B) and GPIO1/2 high-Z while VIN_5V is off
  (they otherwise back-power +3V3_LOGIC through R140 / the I2C parts).
- Never drive ESP GPIO40 (U7 drives it) and never pull down GPIO35 / FPGA ball 35.
- VCC_RF antenna bias is not current limited: a shorted antenna burns R5.
- Firmware must never request >5 V PD (the PD I2C pull-ups and the module are on raw VBUS).
- Boot mode / EN are not reachable from the carrier: recovery is on the programming carrier.

# Earlier snapshot notes (2026-09-27)

Regenerated 2026-09-27 after the always-on controller / GPIO power-control and
OCXO linear-regulator changes, compact thermal-area placement, direct PPS indicator, VCC_RF antenna bias, GPIO40 GPS reset and connector-exit routing cleanup. Native ERC, DRC, unconnected-item and schematic-parity
counts are zero. Native drill-to-pad audit finds no vias within the 0.05 mm drill margin.
`EXPORT.json` and `assembly-finalization.json` identify these source-matched outputs.

This remains an unqualified prototype. Review JLCPCB U15 orientation and other
placement previews, USB power sequencing/inrush, total source-current budget,
LDO/OCXO warm-up temperature and timing, RF and optical performance on hardware.
The daughterboard, OCXO, OLED and mechanical hardware are manually installed.
See `../docs/power-control.md` for the new GPIO contract and thermal limitations.
Existing broader layout-audit findings are not equivalent to native DRC results;
see the review notes before treating this as production-qualified.
