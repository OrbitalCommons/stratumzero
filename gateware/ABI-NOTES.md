# Gateware notes on `docs/fpga-spi-abi.md` (v1.2)

The gateware implements the register map, transaction format, event record
layout and STATUS/CONTROL bit assignments of ABI 1.0 as written. This file
lists the one place where the spec could not be met on this board, proposed
spec clarifications, and behaviour the spec leaves open, so the firmware and
the spec can be aligned. None of these change a register address or bit
position.

`ABI_VERSION` is `0x00010002`:
- minor 1 added `CONTROL` bit 8, `display_gray` (the time word shown as
  `w ^ (w >> 1)`). Within a second exactly one LED changes per step. The
  re-zero at the PPS is a resynchronisation: it is a single-LED change from
  `0xFFFF` (Gray `0x8000`), and more than one if the word had not reached
  `0xFFFF` when the PPS arrived.
- minor 2 added `ALIGN_PRESET` (`0x14`, R/W, 32-bit unsigned, reset 0). On
  each `pps_align` reload the accumulator loads `{16'd0, ALIGN_PRESET}`
  instead of 0, advancing all optical edges by `ALIGN_PRESET / 2^48` s to
  cancel digital pipeline lag plus electro-optical LED delay. When
  `ALIGN_PRESET != 0`, early-wrap hold at `0xFFFF` is bypassed so the
  `0xFFFF -> 0x0000` second boundary advances by the same amount; the next
  PPS arrives while `acc_hi` is already `0x0000` and cleanly reloads
  `acc_lo <= ALIGN_PRESET`.

## 1. Deviation: `TICK_HZ` is 10 000 000, not 80 000 000 (hardware limit)

The spec targets an 80 MHz tick from the PLL (OCXO x 8). On the UP5K the only
PLL (`SB_PLL40_*`, bel X12/Y31) drives its output through the IO cell of
**ball 35 (IOT_46b_G0)**. Ball 35 is `GPS_PPS`, an input, and nextpnr refuses
the placement:

```
ERROR: PLL 'p' couldn't be placed anywhere, no suitable BEL found.
    PLL bel 'X12/Y31/pll_3' cannot be used as it conflicts with input 'GPS_PPS$sb_io' on pin '35'.
```

This is the iCE40 PLL/IO sharing rule (the shared pad can only be an output
while the PLL is used), not a timing problem. Feeding PPS through the global
buffer path (`SB_GB_IO`) or the DDR `D_IN_1` path of the same pad was tried and
hits the same conflict, as does `PLLOUTCORE`.

So the default build clocks the timebase directly from `OCXO_10M` (ball 44,
`SB_GB_IO` global): **`TICK_HZ` = 10 000 000, 100 ns per tick**. This matches
the board's own timing doc (`timing-and-displays.md`: "one raw tick = 100 ns",
"152 or 153 clock ticks" per optical LSB). Everything else is unchanged:
`TICK_HZ` reports the rate, and `PHASE_INC = round(2^48 / PPS_PERIOD)` still
fits in 32 bits (about 28 147 498 at 10 MHz).

**Firmware must read `TICK_HZ` rather than assume 80 MHz.**

Proposed spec text (Clocks and domains): "`TICK_HZ` reports the tick rate.
RFC v1 hardware: 10 000 000 (OCXO direct; the PLL is unusable because
GPS_PPS occupies ball 35). A future revision with PPS moved may use the PLL
(target 80 000 000)."

Hardware recommendation for the next board revision: move `GPS_PPS` off ball
35. Checked by place-and-route of the `USE_PLL=1` build with `GPS_PPS`
moved to ball 37, 43 or 45: the PLL places in all three cases. The gateware keeps a working `USE_PLL=1` build option
(`SB_PLL40_CORE`, 10 -> 80 MHz, `tb_pll` covers it in simulation). In those
experiments the tick domain closed at 35-37 MHz. An 80 MHz tick also needs the
32-bit phase-accumulator add and the 32-bit trigger-out width/period counters
pipelined. The 64-bit tick counter and compares are already segmented.

## 2. Clarifications proposed for the spec

### FIFO

- **Empty FIFO:** words read from `FIFO_DATA` when no record is available
  return `0x00000000` (record type 0 = "no record") and pop nothing.
- **Pop granularity:** a word is popped only after all 4 of its bytes have been
  clocked. If CS rises mid-word, that word stays at the head.
- **`FIFO_LEVEL`** counts complete unread records, `floor(unread_words / 4)`.
  Firmware should read exactly `4 * N` words with `N <= FIFO_LEVEL`. Reading
  a non-multiple of 4 words leaves the stream mid-record.
- **Depth:** 512 records (16 EBR, 128-bit wide RAM).
- **Sequence numbers** advance for every *detected* event of that type,
  including events that were dropped. A gap in `sequence` therefore says
  exactly how many records of that type were lost. `overflow_before` is set on
  the first record written after any drop.
- **Same-tick events** are written in the order PPS, then trigger-in, then
  trigger-out. Each record's `PPS_COUNT` word includes a PPS captured at the
  same tick, so a trigger coincident with PPS n carries `PPS_COUNT = n`.
- A drop also happens if two trigger-in edges arrive within the same one-record
  slot window (edges 1 tick apart while a PPS record is being written). This
  is flagged like any other overflow.

### Capture latency (firmware subtracts this)

- The input pin is sampled by the IO-cell input register (first synchroniser
  stage) and then by a fabric register. The recorded tick is
  **(counter value at the moment of the pin edge) + 2**. The edge itself lies
  in `[T(c-2), T(c-1))`, where `T(n)` is the instant the counter becomes `n`.
  The unbiased estimate is therefore `c - 1.5` ticks, before the pad and
  board delays that the RFC calibration measures. The same latency applies to
  PPS (`PPS_TICK`, type 1) and trigger-in (types 2/3), so intervals between
  them are exact to ±1 tick quantisation. Verified in `tb_capture` and `tb_pll`.
- **Trigger-out** has no such offset. The output register rises on the clock
  edge where the counter becomes `TRIG_OUT_AT`, and the type-4 record carries
  exactly `TRIG_OUT_AT` (`tb_trigout`). An external J7->J6 loopback is
  expected to capture `AT + 2` (+1 if the external delay exceeds about one tick).

### Display

- **`display_valid`** = timebase running (`ocxo_ok && pll_locked`) and
  - mode 0: never valid (blank);
  - mode 1: `PHASE_INC != 0` and `pps_recent` and, if `pps_align`, at least
    one PPS alignment since mode 1 / `pps_align` were selected;
  - modes 2 and 3: always valid (test patterns), but they still need the OCXO,
    because LED data is registered in the timebase domain. With no OCXO
    fitted the LEDs stay blank in every mode.
- **Alignment latency:** with `pps_align`, the LED word becomes 0 on the
  clock edge where the counter becomes `PPS_TICK + 2` (pin edge + 4). After that
  it follows `word(T) = floor((T - PPS_TICK - 3) * PHASE_INC / 2^32) mod 2^16`
  exactly (verified tick by tick in `tb_display`). Every optical LSB boundary
  therefore lags true time by 4 to 5 ticks (450 ns on average, 0.03 LSB) plus
  pad and LED driver delay. Proposal for a later minor version: an
  `ALIGN_PRESET` register loaded into the accumulator at alignment instead of
  0, so the firmware can cancel the fixed lag.
- **Early-wrap protection:** with `pps_align`, if the accumulator reaches
  0xFFFF before the PPS (`PHASE_INC` slightly too large), the word holds at
  0xFFFF for up to 8 LSB (about 122 µs) waiting for the PPS, so no false second is
  shown. If the PPS is later than that, the word wraps and catches up the held
  LSBs (holdover), and `pps_recent` and `display_valid` drop 1.5 s after the
  last PPS.
- **`PHASE_ADJ`** takes effect within about 0.5 µs. With `pps_align`, the next PPS
  re-zeroes the accumulator and discards the trim, so `PHASE_ADJ` is mainly
  useful with `pps_align = 0`.
- **Walking one:** one column per 2^21 ticks (0.21 s at 10 MHz), bit 15 first,
  position `= TICK[24:21]`.
- **`DISPLAY_WORD`** returns the LED data register, which is 0 whenever the
  display is disabled or invalid.
- `LED_OE_N` is driven by the control domain. It is low only when
  `display_enable && display_valid && !watchdog_expired`, so it blanks within
  a few control cycles of OCXO loss even though the timebase clock has stopped.

### Trigger out

- `TRIG_OUT_AT` must be at least about 8 ticks after the `TRIG_OUT_AT_HI` write
  lands; in practice schedule at least 10 µs ahead. A target that is already
  in the past **never fires**, and the spec has no "late" indication. Proposal:
  STATUS bit 7 `trig_out_armed` so the firmware can see that a pulse is still
  pending.
- Arming is accepted while `trig_out_enable = 0`, but starts that happen while
  disabled are suppressed: no pulse and no record. A one-shot is consumed. Clearing
  `trig_out_enable`, or a watchdog expiry, forces the output low and disarms.
- `TRIG_OUT_WIDTH = 0` is treated as 1. If `WIDTH >= PERIOD` in periodic mode,
  the output stays high. `PERIOD = 1` restarts every tick.
- Every pulse start writes a type-4 record. A fast periodic output therefore
  fills the FIFO, which is flagged as overflow. Proposal: a CONTROL bit to
  record only the first pulse of a periodic train.
- Writing `TRIG_OUT_AT_HI` again re-arms with the new target. Any pending
  target or running periodic train is replaced.

### Watchdog, clocks, reset

- The watchdog runs from configuration. If the firmware has not kicked it
  within 2 s of CDONE, `watchdog_expired` is already set, which is harmless at
  boot because `CONTROL` is 0. Bring-up step 4 clears it.
- On expiry the gateware clears `CONTROL.display_enable` and
  `CONTROL.trig_out_enable`, so they read back as 0. Enables written while still
  expired are stored but masked until the next kick.
- The watchdog timebase is the HFOSC (±10 % per datasheet), so "2 s" means
  1.8 to 2.2 s.
- **`ocxo_ok`**: OCXO/8 edges seen within about 2.7 µs, and the count over a 2.73 ms
  HFOSC window within ±25 % of 10 MHz. A stopped OCXO is detected in about 3 µs
  (`tb_safety`: outputs safe 2.6 µs after the clock stopped).
- **`pll_locked`** in the default (no-PLL) build means "timebase clock is
  running" (tick-domain heartbeat seen by the control domain). In `USE_PLL=1`
  builds it is also qualified by `SB_PLL40 LOCK` held for 4096 control cycles.
- **Loss of `ocxo_ok` or `pll_locked` resets the timebase domain.** That
  resets TICK, PPS_COUNT, PPS_TICK, PPS_PERIOD, TRIG_COUNT and sequence numbers,
  clears the FIFO and disarms trigger-out. When the clock returns, TICK restarts
  from 0 and the CONTROL/config registers are re-applied. The firmware must
  treat this as a new session (spec: "Reset/rollover breaks continuity").
  `pps_seen` and `fifo_overflow` are control-domain sticky bits and survive.
- While the timebase is down, timebase-domain registers (`TICK_*`, `PPS_*`,
  `TRIG_COUNT`, `DISPLAY_WORD`) read 0.
- `PPS_PERIOD` saturates at 0xFFFFFFFF.
- `TICK_HI` / `PPS_TICK_HI` without a preceding `*_LO` read return the last
  latched value (0 after reset).

### SPI link timing

- Control clock is HFOSC/2 = 24 MHz. A read of a timebase-domain register
  needs a request/acknowledge round trip into the 10 MHz domain. The
  worst case is about 550 ns from the end of the command byte, inside the 800 ns dummy byte
  at the maximum 10 MHz SCK. At lower SCK, or with pauses, the margin grows.
  **Do not run the link above 10 MHz.**
- MISO is driven at all times: low while CS is high, junk (0) during the
  command and dummy bytes.
- Consecutive transactions need no CS-high gap beyond normal SPI practice
  (the testbench uses 200 ns).
