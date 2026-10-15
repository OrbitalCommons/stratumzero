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
(ML1220 only; never a primary CR1220).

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
