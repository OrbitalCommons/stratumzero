# StratumZero reference fixture (rev B: breakout + dead-bug)

The bench reference for [calibration-strategy.md](../../validation/calibration-strategy.md)
§3–§4. It merges the A1 PPS fan-out and the A2 photodiode comparator
([adapter-boards.md](../../validation/adapter-boards.md)) into one small dead-bug board.
That board is wired to an off-the-shelf
[SparkFun GNSS Timing Breakout ZED-F9T](https://www.sparkfun.com/sparkfun-gnss-timing-breakout-zed-f9t-qwiic.html)
(5 ns 1σ PPS, 8 ns EXTINT time marks).

![Wiring diagram](reference-fixture-deadbug.svg)

[`reference-fixture-deadbug.svg`](reference-fixture-deadbug.svg) is the only design file. Rev A was a custom KiCad board
(ZED-F9T module, USB bridge, threshold DAC). It was dropped for this build, because the
breakout already provides the receiver, the antenna bias, USB and 3.3 V. Rev A is in git
history at `e7f2109`.

**Status: not built or measured.**

## What the dead-bug board does

- **PPS fan-out (U1, SN74AHCT125N at 5 V).** The breakout's E2 PPS SMA feeds three
  buffers, each with a 33 Ω source resistor:
  - PPS-A goes to TICC chA.
  - PPS-B goes to StratumZero TRIG IN.
  - The third buffer drives D1, the reference LED. D1 uses the same YLED1206G and
    470 Ω ∥ 47 pF network as a display cell.

  AHCT inputs accept the F9T's 3.3 V edge directly.
- **Photodiode comparator (U2, TLV3501AID at 3.3 V).**
  - Input: DET10A2 into a 49.9 Ω termination, then a 100 Ω series resistor.
  - Threshold: 3.3 V → 10 kΩ → 2 kΩ 25-turn trimmer, giving 0–550 mV at TP VTH. It is
    filtered by 1 kΩ / 100 nF.
  - The 3.3 V output goes through 33 Ω to the breakout's J6 EXTINT, for UBX-TIM-TM2
    time marks.
  - The same output also drives U3 (AHCT125 at 5 V), which feeds EDGE-A (TICC chB)
    and EDGE-B (TRIG IN alternate, or scope).
- **Power** comes from the breakout's J7: 5 V (USB VBUS) and 3.3 V (AP2112K). One USB
  cable to the PC powers both boards.

## Bill of materials (dead-bug board)

| Ref | Part | Qty |
|---|---|---|
| U1, U3 | SN74AHCT125N (DIP-14) | 2 |
| U2 | TLV3501AID (SOIC-8) | 1 |
| D1 | YLED1206G | 1 |
| R4–R6, R8, R9 | 33 Ω | 5 |
| R7 | 470 Ω 1 % | 1 |
| R10 | 49.9 Ω 1 % | 1 |
| R26 | 100 Ω | 1 |
| R11 | 100 kΩ | 1 |
| R2 / R3 | 10 kΩ / 1 kΩ | 1 each |
| RV1 | 2 kΩ 25-turn trimmer (e.g. Bourns 3296W-1-202) | 1 |
| R27 | 22 kΩ, optional extra hysteresis (OUT → +IN) | 0–1 |
| C1 | 47 pF C0G | 1 |
| C2, C5–C7 | 100 nF X7R | 4 |
| C3, C4 | 10 µF | 2 |
| — | Edge SMA jacks (PPS IN, PD IN, four outputs) | 6 |
| — | Single-sided copper-clad FR4, about 90 × 60 mm | 1 |

Cables, splitter and instruments are listed in the diagram. The instruments are covered in
[master-clock.md](../../validation/master-clock.md) and calibration-strategy.md §3.

## Before first use

1. Check the breakout's module marking. The -00B is L1/L2 and the -10B is L1/L5; the
   antenna must cover the same bands.
2. Configure the ZED-F9T and save the settings to flash:
   - TP1: 1 Hz, 100 ms, rising edge on the second, UTC, only when locked.
   - TP2: 10 MHz, 50 %.
   - Survey-in, or a fixed position.
   - Enable UBX-TIM-TP and UBX-TIM-TM2.
3. **Self-check:** point the DET10A2 at D1 and log TICC chB − chA. This measures
   the LED + detector + comparator delay (§4.4 budget). Record it at each threshold you use.
4. Measure every coax delay once, and record it in the calibration log.

Datasheets: [ZED-F9T](../../libraries/datasheets/ZED-F9T-integration.md),
[SparkFun schematic](../../libraries/datasheets/SparkFun_GNSS_Timing-ZED-F9T_Schematic.pdf),
[SN74AHCT125](../../libraries/datasheets/sn74ahct125.md),
[TLV3501](../../libraries/datasheets/tlv3501.md).
