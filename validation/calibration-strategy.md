# Calibration strategy and precision floor

What StratumZero can and cannot resolve with the beta hardware (10 MHz OCXO
timebase, MAX-M10S single-band GNSS), which reference we validate against,
and how each unit is calibrated. Companion to
[webcam-method.md](webcam-method.md) (how to measure with a camera),
[test-plan.md](test-plan.md) (bring-up order) and
[master-clock.md](master-clock.md) (bench reference purchase).

All numbers are 1σ (RMS) unless marked. "Calculated" means derived here from
the cited specs; nothing in this document has been measured on hardware yet.

## 1. Summary

| Output | Floor, beta board (10 MHz ticks) | What limits it | With the next-revision fixes |
|---|---|---|---|
| Internal timescale vs UTC (FPGA tick ↔ UTC), GNSS-locked, ≥ 1000 s filter | **≈ 10–20 ns** (dominated by single-band GNSS bias, after calibration) | MAX-M10S absolute bias (ionosphere, antenna/cable, receiver delay) | ≈ 5 ns with a dual-band timing receiver |
| One trigger-in timestamp (single shot) | **≈ 30 ns RMS, ±50 ns worst case** | 100 ns capture tick (uniform quantization) | ≈ 4–6 ns at 80 MHz (PLL) |
| Repetitive trigger (N events, asynchronous to the OCXO) | **≈ 30 ns / √N → ≈ 3 ns at N = 100**, then the timescale floor | quantization averages out; GNSS bias remains | sub-ns averaging, same bias floor |
| Trigger-out edge placement | **≈ 30 ns RMS** + calibrated output delay | 100 ns scheduling grid + timescale | ≈ 4–6 ns |
| Optical display, one bit transition | **≈ 30 ns RMS** if the display phase is disciplined (≈ 45 ns with raw `pps_align`), plus a calibrated LED delay | 100 ns tick on transitions; PPS jitter if re-aligned every second | ≈ 5–10 ns |
| What a camera measures per frame | **≈ 0.6–1.2 µs per row** at 100 µs exposure ([webcam-method.md](webcam-method.md)) | camera exposure integration and shot noise, not StratumZero | unchanged (camera-limited) |
| Camera-measured latency after averaging | **≈ 100 ns after ~100 frames; ≈ 40 ns after ~1000** | camera noise / √N down to the display floor | ≈ 10 ns floor |
| NTP over Wi-Fi | **≈ 0.1–1 ms** offset jitter at the client | Wi-Fi latency asymmetry; the server's own stamping is µs-level | wired PTP would be needed for better |
| Holdover (no GNSS), 1 hour | **≈ 0.3–4 µs** | OCXO temperature sensitivity (±1 ppb class), then aging | better thermal enclosure |

So the display is **20–40× more precise than any camera can read in one
frame**. For the core use case, calibrating cameras and other devices, the beta
board's 10 MHz timebase is not the bottleneck. It only matters for single-shot
electrical timestamps and for verifying the board itself.

## 2. Error sources (calculated)

### 2.1 Capture quantization (FPGA)

- Timebase: 10 MHz straight from the OCXO; the UP5K PLL cannot be used
  because GPS_PPS occupies ball 35, the PLL output pad
  ([gateware/ABI-NOTES.md](../gateware/ABI-NOTES.md)). Tick T = 100 ns.
- An edge asynchronous to the tick is captured with uniform error in
  [0, T): **σ_q = T/√12 = 28.9 ns**, worst case ±50 ns about the mean. The
  fixed part (captured tick = pin edge + 2 ticks through the synchroniser;
  ½-tick mean offset) is a known constant, subtracted in firmware.
- Because the OCXO is free-running relative to UTC, successive PPS and trigger
  edges land at varying tick phases, so **quantization averages out**:
  σ ∝ 1/√N for repeated measurements. Single events cannot be averaged.

### 2.2 GNSS time pulse (MAX-M10S)

- Time pulse accuracy: **30 ns RMS, 60 ns 99 %** (u-blox MAX-M10S data sheet,
  as cited in [master-clock.md](master-clock.md)).
- Part of that is the receiver's own **pulse granularity**: the pulse is placed
  on the receiver's internal clock grid, reported per pulse as the
  quantization error `qErr` in UBX-TIM-TP (the M10 interface description shows
  a `tpGran` of 43 ns). Applying `qErr` to each captured PPS removes most of
  that sawtooth; the remainder is noise plus a slowly varying bias.
- **Bias (does not average):** single-frequency ionospheric model residual
  (several ns to tens of ns depending on conditions), antenna cable and LNA
  delay (≈ 5 ns/m for coax, calibratable), receiver internal delay
  (calibratable against a reference on a shared antenna).

### 2.3 OCXO (Abracon AOC97FAJC-10.0000)

From the [AOC97 data sheet](../libraries/datasheets/AOC97.md):
±10 ppb over temperature, **±1 ppb temperature slope**, ±5 ppb vs supply,
±5 ppb vs load, **±3 ppb/day aging** (after 30 days), 3 min warm-up,
−151 dBc/Hz max at 1 kHz.

- **Within one second** (interpolating events between two PPS captures) the
  OCXO contributes picoseconds; it is negligible next to 2.1 and 2.2.
- **Discipline time constant.** GNSS phase noise is white at ~42 ns per
  second (2.1 ⊕ 2.2), i.e. Allan deviation ≈ 4×10⁻⁸/τ. A good OCXO sits near
  10⁻¹¹ to 10⁻¹² at 1–1000 s (typical for the class; the data sheet gives no
  ADEV, so measure it, see §5). The crossover is around **τ ≈ 1000–3000 s**:
  filter the PPS-to-tick fit over roughly that long and the timescale noise
  falls to ≈ 42 ns/√1000 ≈ **1–2 ns**, leaving the GNSS **bias** as the floor.
- **Holdover** (GNSS lost), time error x(t) ≈ x₀ + y₀t + ½at² + temperature:
  - residual frequency after a 1000 s fit, y₀ ~ 1×10⁻¹¹ → 36 ns per hour;
  - aging a = 3 ppb/day = 3.5×10⁻¹⁴ s⁻¹ → ½at² = 230 ns after 1 h, 130 µs
    after 1 day;
  - temperature: 1 ppb/°C × 1 °C × 3600 s = **3.6 µs per hour per °C**.
  Holdover is thermally limited: keep the case closed, wait for thermal
  equilibrium, and treat beyond-an-hour holdover as microsecond-class.

### 2.4 Display (optical output)

- The display word is the top 16 bits of a 48-bit phase accumulator advanced
  every tick, so **every bit transition happens on a 100 ns tick boundary**.
  Relative to the ideal transition time k/65536 s the error is uniform over one
  tick: 28.9 ns RMS. It is deterministic given the accumulator state, so a
  decoder that knows `PHASE_INC` could model it, but a camera cannot use that
  (it sees µs).
- **Re-alignment.** With `pps_align` the accumulator is zeroed at every
  captured PPS (+2 ticks), so each second inherits that PPS's capture
  quantization and receiver jitter: ≈ √(29² + 30²) ≈ **42 ns** per second.
  With the display phase instead steered by firmware from the filtered
  timescale (`PHASE_ADJ`, `pps_align` off), this drops to the 29 ns transition
  grid. *Firmware change recommended* (it also gives continuous display in
  holdover, which the firmware does not support yet).
- **Accumulator rate.** `PHASE_INC = round(2⁴⁸ / 10⁷)`: rounding error ≤ 0.5
  count in 2.8×10⁷, i.e. ≤ 18 ppb, ≤ 18 ns of drift per second. With per-second
  re-alignment this is negligible; with firmware steering, fold it into the
  steering.
- **Electro-optical delay** (FPGA output register → SN74LVC541A → gate driver →
  AO3400A → LED light): a fixed offset of order 100 ns to a few hundred ns
  (the gateware estimates the display goes to 0 about 450 ns after true PPS),
  with a few ns of column-to-column skew. It is **calibrated per unit and per
  column** with a photodiode (§4.2). Its jitter is ns-class.

### 2.5 Trigger input and output

- Input: SMA → divider → TLV3501 comparator (4.5 ns typical, 0.5 ns skew,
  delay depends on overdrive) → buffer → FPGA. The delay is a few ns, mostly
  fixed for a given input amplitude and slew rate; calibrate it at the
  amplitude the user will use (5 V logic recommended,
  [adapter-boards.md](adapter-boards.md)).
- The receiver also timestamps the same edge (UBX-TIM-TM2 on EXTINT, with its
  own accuracy estimate per message, limited to one mark per epoch). It is a
  second, independent timestamp with its own quantization; combining the two
  for slow triggers modestly beats either alone.
- Output: the FPGA raises TRIG_OUT exactly on the requested tick, so placement
  error = timescale error + the 100 ns scheduling grid (request the nearest
  tick: ≤ ±50 ns) + the SN74AHCT1G125 output delay (≤ 6 ns max at 5 V,
  calibrated).

## 3. Reference selection

To validate a floor of tens of ns, the reference must be ~5–10× better: **a few
ns**.

| Reference | PPS accuracy | Role | Verdict |
|---|---|---|---|
| Time Machines **TM3000A** ($999.99; [master-clock.md](master-clock.md)) | ±20 ns jitter (MediaTek MT3333, single-band consumer receiver, quoted by the vendor) | NTP/PTP server, OCXO 10 MHz, convenient PPS distribution | **Keep for NTP/PTP and the 10 MHz reference.** Its PPS is the same class as the board's MAX-M10S, so it cannot validate tens-of-ns claims. |
| **u-blox ZED-F9T** dual-band timing receiver, e.g. [SparkFun GNSS Timing Breakout ZED-F9T](https://www.sparkfun.com/sparkfun-gnss-timing-breakout-zed-f9t-qwiic.html), $309.95 | **5 ns 1σ** absolute, 2.5 ns differential, ±4 ns jitter, 8 ns time-mark resolution ([data sheet](https://cdn.sparkfun.com/assets/7/a/e/d/3/ZED-F9T-00B_DataSheet_UBX-18053713.pdf)) | **Primary time reference** for all ns-level tests | **Buy.** Dual-band removes most of the ionospheric error that dominates single-band receivers. Needs a multi-band (L1/L2 or L1/L5) antenna. |
| **TAPR TICC** time-interval counter, [$249 kit](https://tapr.org/product/tapr-ticc/) | < 60 ps resolution, < 100 ps jitter, 2 channels, 10 MHz reference input | Measures every edge (reference PPS vs DUT PPS, trigger-out, photodiode) | **Buy.** Reference it to the TM3000A 10 MHz. |
| GPS-disciplined rubidium | sub-ns short-term, ~µs/day holdover | Long holdover characterisation only | Optional; not needed for beta. |

The bench wiring (breakout, dead-bug PPS fan-out and photodiode comparator,
cables) is drawn in [boards/reference-fixture](../boards/reference-fixture/README.md).

Shared-antenna arrangement: one multi-band timing antenna → splitter → ZED-F9T,
TM3000A and the board (DC-blocked port). The board-minus-reference difference
then cancels satellite clock and orbit errors and most tropospheric delay,
leaving the board's single-band ionospheric error, receiver bias and cable
delays, which is exactly what we want to measure and calibrate. Measure each
cable's delay once with the TICC (swap test) and record it.

## 4. Calibration plan

Three layers: per-design constants (gateware/firmware, same for all units),
per-unit calibration (bench, stored on the unit), and continuous discipline
(runtime).

### 4.1 Per-design constants (from source, verified once)

| Constant | Value | Source |
|---|---|---|
| Capture latency | +2 ticks, then ½-tick mean | gateware/ABI-NOTES.md |
| Display zero after PPS | PPS tick + 2 | gateware/ABI-NOTES.md |
| Trigger-out | rises on `TRIG_OUT_AT` exactly | gateware/ABI-NOTES.md |
| Tick rate | read `TICK_HZ` (10 MHz on beta) | ABI |

### 4.2 Per-unit bench calibration (about 2 hours per unit)

Setup: shared antenna as in §3, ZED-F9T PPS as the time reference, TICC
referenced to the TM3000A 10 MHz, unit warmed up ≥ 30 min with the case
closed.

| Step | Measure | Method | Stored constant |
|---|---|---|---|
| 1 | Receiver + cable bias | TICC: board PPS (TP13) vs ZED-F9T PPS, 2 h, `qErr`-corrected | `gnss_bias_ns` (mean), with σ |
| 2 | OCXO frequency and short-term ADEV | TICC timestamps of the board's PPS-to-tick ratio, or the OCXO via test point vs the 10 MHz reference | report only; checks the disciplining time constant |
| 3 | Trigger-in path delay | Split ZED-F9T PPS (A1 adapter, 5 V) to the TICC and the board's TRIG IN; board timestamp minus TICC | `trig_in_delay_ns` at the stated amplitude |
| 4 | Trigger-out delay | Schedule pulses on whole seconds; TICC: TRIG OUT vs reference PPS | `trig_out_delay_ns` |
| 5 | Display electro-optical delay and rise, per column | Photodiode + comparator (A2 adapter) on each column in turn, TICC vs reference PPS at known word transitions; threshold sweep for the rise profile (§4.4) | `led_delay_ns[16]`, `led_rise_ns[16]` |
| 6 | Camera self-check | Webcam at 100 µs exposure, 1000 frames, against a reference LED or a second unit | pass/fail: offset within the budget |
| 7 | NTP | `chronyc`/`ntpdate -q` against the TM3000A, wired client where possible | report only |

Constants are stored on the unit (NVS) under a calibration record with board
serial, firmware and gateware IDs, reference used and date. They are reported
by the API (`GET /api/status`, calibration section) and applied by the
firmware. Recalibrate after any gateware change that touches capture or display
timing, after hardware rework, and yearly.

### 4.4 Optical edge calibration: delay and rise time

The quantity that matters to a camera is when the light crosses its
half-intensity point, relative to UTC. Measure it with light, not with the
FPGA output.

**Signal chain.** Fast photodiode looking at one column through a small
aperture (mask the others) → A2 adapter: TLV3501 comparator with an adjustable
threshold → 5 V logic → **TAPR TICC channel B**. ZED-F9T PPS → TICC channel A.
The TICC (60 ps resolution, referenced to the 10 MHz) gives the light-edge
time relative to the reference second directly.

**Which edges.** In time-word mode bit *k* (column *k*, bit 15 = leftmost)
toggles at known instants: every column falls together at the second
rollover (word 0xFFFF → 0x0000, the edge aligned to PPS), and bit 15 rises at
0.5 s. Higher-order columns toggle slowly enough for the TICC (bit *k* toggles
every 2^(16−k)/65536 s, so bit 15 at 2 Hz, bit 10 at 64 Hz). The lowest bits
toggle at tens of kHz; measure them on the rollover edge only (TICC gating, or
the A2 adapter's enable driven by the board's TRIG OUT scheduled just before
the second).

**Rise time by threshold sweep (equivalent-time sampling).** Step the
comparator threshold from 10 % to 90 % of the detector's steady-state level and
record the mean TICC delay at each step (≈ 100 edges per step to average the
picosecond jitter). Delay vs threshold *is* the rising edge's shape, sampled at
60 ps resolution, with no fast oscilloscope needed. Report `led_delay_ns` at the
50 % point and `led_rise_ns` as the 10–90 % interval, per column; repeat for
the falling edge. A ≥ 500 MHz oscilloscope on the photodiode output gives the
same waveform directly, if available, and is a good cross-check of the sweep.

**Detector speed** must be well under the LED edge (expected tens of ns from the
AO3400A/470 Ω/47 pF driver):

| Detector | Rise time | Use |
|---|---|---|
| Thorlabs DET36A2 (Si, large area; the A2 default) | 14 ns max | Delay at 50 % only; too slow to measure rise |
| **Thorlabs DET10A2** (Si) | **1 ns max** | **Recommended**: delay and rise; small area, so place it close or add a lens |
| Thorlabs DET025A (Si) | 70–155 ps (2 GHz) | Only if the edge proves to be a few ns |

Catalogue rise times: [Thorlabs DET catalogue pages](https://www.thorlabs.com/catalogpages/V21/1570.PDF);
prices change, so check the current listing.

**Using the ZED-F9T alone (no TICC).** Its EXTINT time-mark input can take the
comparator output directly: UBX-TIM-TM2 then reports the light edge in UTC with
**8 ns resolution** and ≈ 5 ns accuracy, but only the last rising and last
falling edge per navigation epoch. That is enough to check the 50 % delay on
slow columns (8 ns resolution averages down over many seconds); it is not fine
enough for a rise-time sweep. The same EXTINT trick timestamps a camera's
exposure-strobe output in UTC, which is useful for camera latency
([webcam-method.md](webcam-method.md) §6.3).

**Expected budget.** Photodiode + comparator delay ≈ 5–6 ns (measured once by
swapping the photodiode for a fast LED driven from the reference PPS) is
subtracted. After that, per-column 50 % delay uncertainty ≈ 1 ns (TICC plus
averaging), which is far below the display's 29 ns transition grid.

### 4.3 Continuous discipline (runtime)

- Fit captured PPS ticks (`qErr`-corrected, cable/receiver bias applied) to
  UTC with a time constant around 1000 s (tunable; see §2.3), with outlier
  rejection on the per-pulse residual.
- Publish an uncertainty with every time value: discipline residual ⊕
  calibration uncertainty ⊕ the relevant quantization term (single-shot
  events: 29 ns). `GET /api/time` already carries an uncertainty field.
- Steer the display phase from the filtered timescale rather than raw PPS
  (§2.4) once the firmware supports it; keep `pps_align` as the fallback.
- In holdover, widen the published uncertainty by the §2.3 model (about
  4 µs/hour/°C until measured) and keep the display running with that
  uncertainty, instead of blanking.

## 5. Upgrades that move the floor

In order of gain per cost:

1. **Move GPS_PPS off ball 35** (next PCB revision; balls 37, 43 or 45 work).
   That frees the PLL: 80 MHz ticks give 3.6 ns RMS single-shot quantization
   (8× better). The gateware already has a `USE_PLL=1` build. It needs some
   pipelining, since 80 MHz did not close as is.
2. **Firmware display steering** (§2.4): 42 → 29 ns on the display, plus
   continuous holdover display. Firmware only.
3. **Apply `qErr`** (not implemented yet in firmware): removes most of the
   receiver's pulse sawtooth.
4. **Dual-band timing receiver on the board** (ZED-F9T class): absolute
   timescale ≈ 5 ns instead of 10–20+ ns, at a large cost and power increase.
   Only worth it if electrical-timestamp customers need it.
5. **Fine-time TDC in the FPGA** (carry-chain delay line on the capture
   inputs): sub-ns single-shot resolution without a faster clock; research
   effort, temperature calibration needed.

None of these changes what a camera can see per frame. For camera calibration
the beta board is already well below the camera's own limit.

## Sources

- [u-blox ZED-F9T data sheet (UBX-18053713)](https://cdn.sparkfun.com/assets/7/a/e/d/3/ZED-F9T-00B_DataSheet_UBX-18053713.pdf), [ZED-F9T-20B data sheet](https://mouser.com/datasheet/2/1025/ZED_F9T_20B_DataSheet_UBXDOC_963802114_12681-3531872.pdf): 5 ns 1σ absolute, 2.5 ns differential, ±4 ns jitter, 8 ns time-mark resolution.
- [SparkFun GNSS Timing Breakout ZED-F9T](https://www.sparkfun.com/sparkfun-gnss-timing-breakout-zed-f9t-qwiic.html): $309.95 (retrieved 2026-10-20).
- [TAPR TICC kit](https://tapr.org/product/tapr-ticc/): $249, < 60 ps resolution, < 100 ps jitter (retrieved 2026-10-20); [DCC 2016 paper](https://tapr.org/wp-content/uploads/DCC2016-The_TAPR_TICC_Counter_Measuriing_Trillionths_of_a_Second_with_an_Arduino_John_Ackerman_N8UR.pdf).
- [AOC97 OCXO data sheet](../libraries/datasheets/AOC97.md); [MAX-M10S integration manual](../libraries/datasheets/MAX-M10S-integration.md) §3.8–3.9 (time mark, time pulse); [M10 SPG 5.10 interface description](../libraries/datasheets/M10-SPG-5.10-interface.md) (UBX-TIM-TP `qErr`, `tpGran`); [TLV3501](../libraries/datasheets/tlv3501.md); [SN74AHCT1G125](../libraries/datasheets/sn74ahct1g125.md).
- [gateware/ABI-NOTES.md](../gateware/ABI-NOTES.md) for the 10 MHz timebase, latencies and display alignment.
