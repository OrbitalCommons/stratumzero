# FPGA ↔ ESP32 SPI ABI, version 1.0

The contract between the iCE40UP5K gateware (`gateware/`) and the ESP32-S2
firmware (`firmware/`). Both sides implement exactly this. Any change bumps
`ABI_VERSION` and is made in this file first.

## Physical link

- ESP32-S2 is the SPI master, the FPGA a slave. Pins are in
  `boards/stratumzero/docs/integration/calibrator.pcf` (`FSPI_CLK` 15,
  `FSPI_MOSI` 17, `FSPI_MISO` 14, `FSPI_CS` 16 on the SG48 package).
- SPI mode 0 (CPOL=0, CPHA=0), MSB first, up to 10 MHz.
- CS low frames one transaction. Bytes in a transaction are contiguous; the
  master may pause SCLK between bytes.

## Transactions

All registers are 32-bit and transferred big-endian.

```
write:  MOSI  [0x00|addr] [d31..24] [d23..16] [d15..8] [d7..0]
read:   MOSI  [0x80|addr] [0x00]    [x] [x] [x] [x]
        MISO  [junk]      [junk]    [d31..24] ... [d7..0]
```

- Byte 0: bit 7 = 1 for read, 0 for write; bits 6..0 = register address.
- Reads have one turnaround (dummy) byte after the command so the slave can
  latch the value into its shift register.
- A read of `FIFO_DATA` may continue past 4 data bytes: every further 4 bytes
  return the next FIFO word (burst). The FIFO pops one word per 4 bytes clocked.
- Writes to read-only registers are ignored. Unknown addresses read 0.

## Clocks and domains

- **Control domain**: internal 48 MHz HFOSC (or 24/12 MHz divided). Always
  running, so the ID, status and watchdog work even with no OCXO.
- **Timebase domain**: `OCXO_10M` (10 MHz CMOS on ball 44, a global input),
  multiplied by the UP5K PLL. `TICK_HZ` reports the resulting tick rate (target
  80 000 000). If the OCXO is absent the timebase stops and `STATUS.ocxo_ok` is
  0; the display blanks.
- Multi-bit values crossing domains go through handshake or Gray-code
  synchronisers. 64-bit snapshots are coherent: reading `*_LO` latches the
  matching `*_HI`.

## Register map

| Addr | Name | R/W | Description |
|---|---|---|---|
| 0x00 | `ID` | R | Constant `0x4743414C` (`"GCAL"`) |
| 0x01 | `ABI_VERSION` | R | `0x00010002` (major 1, minor 2). Minor 1 added `CONTROL` bit 8; minor 2 added `ALIGN_PRESET` (`0x14`). Firmware checks the minor before using optional features. |
| 0x02 | `BUILD_ID` | R | 32-bit build identifier (git short hash) baked in at synthesis |
| 0x03 | `STATUS` | R | bit0 `ocxo_ok`, bit1 `pll_locked`, bit2 `pps_seen` (any PPS since reset), bit3 `fifo_overflow` (sticky), bit4 `display_valid`, bit5 `watchdog_expired` (sticky until next kick), bit6 `pps_recent` (PPS within the last 1.5 s) |
| 0x04 | `CONTROL` | R/W | bit0 `display_enable`, bits2..1 `display_mode` (0 blank, 1 time word, 2 pattern, 3 walking one), bit3 `trig_in_enable`, bit4 `trig_in_both_edges` (0 = rising only), bit5 `trig_out_enable`, bit6 `pps_align` (reload the display phase on each PPS edge), bit7 `clear_overflow` (write 1, self-clearing), bit8 `display_gray` (ABI 1.1: in display mode 1 the LEDs show the reflected Gray code of the word, `w ^ (w >> 1)`; modes 2 and 3 are unaffected). Reset value 0. |
| 0x05 | `TICK_LO` | R | Free-running 64-bit timebase counter, low word; latches `TICK_HI` |
| 0x06 | `TICK_HI` | R | High word latched by the last `TICK_LO` read |
| 0x07 | `TICK_HZ` | R | Nominal tick frequency in Hz |
| 0x08 | `PPS_COUNT` | R | Number of PPS edges since reset |
| 0x09 | `PPS_TICK_LO` | R | Tick of the most recent PPS edge, low; latches `PPS_TICK_HI` |
| 0x0A | `PPS_TICK_HI` | R | |
| 0x0B | `PPS_PERIOD` | R | Ticks between the last two PPS edges (0 if fewer than 2) |
| 0x0C | `TRIG_COUNT` | R | Captured trigger-input edges since reset |
| 0x10 | `PATTERN` | R/W | 16-bit word shown in display mode 2 (bits 15..0 = LED columns 15..0) |
| 0x11 | `PHASE_INC` | R/W | Display phase increment per tick: `round(2^48 / ticks_per_second)`. The display word is bits 47..32 of a 48-bit accumulator, so it counts 0..65535 once per second (one LSB = 1/65536 s = 15.2588 µs). The ESP writes this from the measured `PPS_PERIOD`. |
| 0x12 | `PHASE_ADJ` | W | Signed 32-bit value added once to the accumulator's bits 47..16 (fine phase trim) |
| 0x13 | `DISPLAY_WORD` | R | Word currently driven on the LEDs (Gray-coded when `display_gray` is set) |
| 0x14 | `ALIGN_PRESET` | R/W | ABI 1.2: unsigned 32-bit sub-LSB phase loaded into accumulator bits 31..0 on each `pps_align` reload (reset 0). Advances all optical edges by `ALIGN_PRESET / 2^48` s to cancel digital pipeline + electro-optical LED delay. When non-zero, early-wrap hold at `0xFFFF` is bypassed so the `0xFFFF -> 0x0000` rollover advances equally. |
| 0x18 | `TRIG_OUT_AT_LO` | R/W | Tick at which the next output pulse starts, low |
| 0x19 | `TRIG_OUT_AT_HI` | R/W | High; writing this word arms the scheduler |
| 0x1A | `TRIG_OUT_WIDTH` | R/W | Pulse width in ticks (min 1) |
| 0x1B | `TRIG_OUT_PERIOD` | R/W | Repeat period in ticks; 0 = one-shot |
| 0x20 | `FIFO_LEVEL` | R | Number of complete records waiting (records, not words) |
| 0x21 | `FIFO_DATA` | R | Burst read of event records (below) |
| 0x30 | `SCRATCH` | R/W | Free register for link self-test |
| 0x31 | `WATCHDOG` | W | Any write kicks the watchdog. If not kicked for 2 s, `display_enable` and `trig_out_enable` are forced off and `watchdog_expired` is set. |

## Event record (FIFO)

Four 32-bit words per record, read in order:

| Word | Content |
|---|---|
| 0 | bits 31..28 `type`, bits 27..24 `flags`, bits 23..0 `sequence` (per-type, wraps) |
| 1 | tick low |
| 2 | tick high |
| 3 | `PPS_COUNT` at capture time |

Types: 1 = PPS edge, 2 = trigger-in rising, 3 = trigger-in falling,
4 = trigger-out pulse start. Flags: bit0 `overflow_before` (records were
dropped before this one), bit1 `pps_recent`. Depth: at least 256 records
(EBRAM). When full, new events are dropped and `fifo_overflow` is set.

## Bring-up sequence (firmware side)

1. Load the bitstream into iCE40 SRAM (CRESET/CDONE), wait for CDONE high.
2. Read `ID` and `ABI_VERSION`; refuse to run on a major-version mismatch.
3. Write and read back `SCRATCH` with a few patterns.
4. Start kicking `WATCHDOG` at least every 500 ms.
5. Wait for `ocxo_ok` and `pll_locked`, then two PPS edges; compute
   `PHASE_INC` from `PPS_PERIOD`, set `CONTROL = display_enable | mode 1 |
   pps_align`.
