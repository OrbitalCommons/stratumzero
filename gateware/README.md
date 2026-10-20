# GPS time calibrator gateware (iCE40UP5K-SG48)

Verilog for the calibrator FPGA: a free-running 64-bit OCXO timebase, PPS and
trigger timestamping into an event FIFO, the 16-bit optical time word, a
tick-scheduled trigger output, and the SPI register interface to the ESP32-S2.

- **Register ABI:** [`../docs/fpga-spi-abi.md`](../docs/fpga-spi-abi.md) v1.0,
  implemented as written.
- **Deviations and clarifications:** [`ABI-NOTES.md`](ABI-NOTES.md). Read
  this before writing firmware. In short, `TICK_HZ` is **10 MHz**: the UP5K
  PLL cannot be used while GPS_PPS sits on ball 35.
- **Pins:** [`../boards/gps-time-calibrator/docs/integration/calibrator.pcf`](../boards/gps-time-calibrator/docs/integration/calibrator.pcf),
  used unmodified. Clock constraints are in `constraints/timing.pcf`.

```
rtl/top.v         clocks (SB_HFOSC, SB_GB_IO, optional SB_PLL40_CORE), IO cells, wiring
rtl/spi_slave.v   SPI mode-0 front end (SCK domain)
rtl/ctrl.v        control domain: registers, watchdog, clock monitors, FIFO read, LED_OE_N
rtl/timebase.v    tick domain: counter, captures, FIFO write, display, trigger-out
rtl/event_ram.v   dual-clock 512 x 128-bit record RAM (16 EBR)
sim/ice40_models.v  behavioural SB_HFOSC / SB_GB_IO / SB_IO / SB_PLL40_CORE for iverilog
tb/*.v            self-checking testbenches (tb_common.vh = harness + SPI master)
scripts/report.py per-clock Fmax and utilisation from the nextpnr report
```

## Architecture

```mermaid
flowchart LR
  subgraph SCK["FSPI_CLK domain"]
    SPI["spi_slave<br/>shift in/out, mode 0"]
  end
  subgraph CTRL["clk_ctrl: HFOSC 24 MHz (always on)"]
    REG["register file<br/>ID / ABI / BUILD_ID / STATUS / CONTROL<br/>shadow config, SCRATCH"]
    WDT["watchdog 2 s"]
    MON["OCXO-present (freq window)<br/>timebase heartbeat / PLL lock"]
    FRD["FIFO read side<br/>word pointer, burst pops"]
    OE["LED_OE_N register"]
  end
  subgraph TICK["clk_tick: OCXO 10 MHz (USE_PLL=1: x8)"]
    CNT["64-bit tick counter"]
    CAP["PPS / TRIGGER_IN<br/>IO reg + sync + edge detect"]
    PPS["PPS count / tick / period / age"]
    FWR["record builder<br/>PPS > trig-in > trig-out"]
    ACC["48-bit phase accumulator<br/>PHASE_INC, PHASE_ADJ, pps_align"]
    LED["LED_BITS register<br/>blank / time / pattern / walk"]
    TOS["trigger-out scheduler<br/>AT, WIDTH, PERIOD"]
    SNAP["snapshot responder"]
  end
  RAM[("event_ram<br/>512 x 128 bit EBR<br/>dual clock")]

  ESP(["ESP32-S2"]) <-->|FSPI| SPI
  SPI -- "cmd/wdata + toggles" --> REG
  REG -- "rd_data (stable by protocol)" --> SPI
  REG -- "shadow cfg + Gray gen,<br/>adj/arm toggles" --> ACC & TOS & LED
  REG -- "snap req toggle" --> SNAP
  SNAP -- "64-bit snap + ack toggle" --> REG
  WDT -- "wd_expired level" --> LED & TOS
  MON -- "tick_rst (async assert)" --> TICK
  GPS_PPS(["GPS_PPS"]) --> CAP
  TRIGGER_IN(["TRIGGER_IN"]) --> CAP
  CAP --> PPS & FWR & ACC
  CNT --> CAP & TOS & SNAP & FWR
  TOS --> FWR
  TOS --> TRIGGER_OUT(["TRIGGER_OUT"])
  FWR -- "1 record / tick" --> RAM
  FWR -- "wr ptr (Gray)" --> FRD
  FRD -- "rd ptr (Gray)" --> FWR
  RAM --> FRD
  ACC --> LED --> LED_BITS(["LED_BITS[15:0]"])
  OE --> LED_OE_N(["LED_OE_N"])
  OCXO(["OCXO_10M"]) --> MON
```

## Clocking

| Domain | Source | Rate | Constraint | Achieved Fmax |
|---|---|---|---|---|
| `clk_ctrl` | `SB_HFOSC`, `CLKHF_DIV=0b01` | 24 MHz (±10 %) | 26.5 MHz | 40.5 MHz |
| `clk_tick` = `clk_ocxo` | `OCXO_10M`, ball 44, `SB_GB_IO` global | 10 MHz | 10 MHz | 38.9 MHz |
| `FSPI_CLK` | SPI master | ≤ 10 MHz, both edges | 20 MHz | 56.1 MHz |

Fmax is from `make` with seed 1 and nextpnr 0.11.1-68. Seeds 2 and 3 give 43.5/42.5, 37.7/37.9 and 55.9/53.2 MHz.

- The **control domain** always runs. ID, SCRATCH, STATUS, the watchdog and
  safe outputs all work with no OCXO fitted.
- The **tick domain** runs from the OCXO. `USE_PLL=1` adds
  `SB_PLL40_CORE` (DIVR 0, DIVF 63, DIVQ 3: 10 -> 80 MHz). That build does
  **not place on this board** because the PLL output needs ball 35's IO cell,
  which is GPS_PPS. It does place with PPS moved to ball 37/43/45, but the tick
  logic then reaches only about 37 MHz. See ABI-NOTES §1.
- An HFOSC of 48 MHz was tried first. The control-domain register and FIFO
  muxing closed at about 43 MHz, so the control clock is HFOSC/2. The spec allows
  "48 MHz (or 24/12 MHz divided)".

### Reset

- **POR:** iCE40 flip-flops are 0 after configuration. A 4-bit counter
  holds the control domain in reset for 8 cycles.
- **`tick_rst`** is asserted by the control domain while
  `!(ocxo_ok && pll_locked)`. It is applied **asynchronously** to every
  tick-domain register and released through a 2-FF synchroniser. So when the
  OCXO stops, `TRIGGER_OUT` and `LED_BITS` go low even though their clock has
  stopped (2.6 µs measured in `tb_safety`), and `LED_OE_N` goes high from the
  control domain.
- **`FSPI_CS` high** asynchronously resets the SPI bit counters.

### CDC

| Crossing | Mechanism |
|---|---|
| SCK -> ctrl | `cmd`, `wdata` registers held for the rest of the frame. `cmd_tog`, `wr_tog`, `ld_tog` toggles through 2-FF synchronisers, edge-detected. |
| ctrl -> SCK | `rd_data` is set ≥ 250 ns before the SCK edge that loads it (dummy byte for word 0, 32 SCK periods for later burst words). |
| ctrl -> tick, config | Shadow registers (CONTROL, PATTERN, PHASE_INC, WIDTH, PERIOD) plus a 2-bit **Gray generation counter**. The tick domain copies all shadows when the synchronised generation changes, and on reset release. |
| ctrl -> tick, events | `adj_tog` (PHASE_ADJ), `arm_tog` (TRIG_OUT_AT_HI) toggles. Data is quasi-static and the toggle is delayed 2 cycles after the data write. |
| ctrl -> tick, level | `wd_expired` 2-FF. |
| tick -> ctrl, values | **Request/acknowledge snapshot.** The control domain sets `snap_sel` and toggles `snap_tog`. The tick domain captures one coherent 64-bit value and toggles its ack. `snap` is stable until the next request. `TICK_LO` / `PPS_TICK_LO` latch the high word from the same snapshot. |
| tick -> ctrl, FIFO | Record-granular write pointer, **Gray-coded**, 2-FF, decoded with a log-depth XOR tree. Drop counter 3-bit Gray. |
| ctrl -> tick, FIFO | Record-granular read pointer, Gray-coded, 2-FF. |
| tick -> ctrl, bits | `pps_seen`, `pps_recent`, `display_valid` 2-FF each. |
| OCXO / tick heartbeat -> ctrl | OCXO/8 and tick/16 square waves, 2-FF, edge timeout and frequency window. |

## Latencies (fixed, verified in the testbenches)

| Quantity | Value | Test |
|---|---|---|
| PPS / trigger-in capture | recorded tick = counter at pin edge **+ 2** (edge lies in `[c-2, c-1)`, so estimate `c - 1.5`) | tb_capture, tb_pll |
| Trigger-out | output register rises on the edge where the counter becomes `TRIG_OUT_AT`; record tick = `TRIG_OUT_AT` exactly | tb_trigout, tb_pll |
| Display alignment | LED word = 0 from counter `PPS_TICK + 2`; then `floor((T - PPS_TICK - 3) * PHASE_INC / 2^32)` | tb_display |
| Display lag vs true PPS | 4–5 ticks (450 ns on average, 0.03 LSB) | tb_display |
| OCXO stop -> outputs safe | ≈ 2.6 µs (OCXO/8 edge timeout 64 control cycles) | tb_safety |
| Watchdog | 2 × CTRL_HZ cycles = 2 s nominal (HFOSC ±10 %) | tb_safety (scaled) |
| SPI timebase-register read | ≤ about 550 ns from end of command byte (budget: 800 ns dummy byte at 10 MHz) | tb_regs |

All pad, board, comparator and LED-driver delays come on top and must be
calibrated (RFC: loopback J7 -> J6, photodiode on the LEDs).

## Resource use (default build, seed 1)

| Resource | Used | Available |
|---|---|---|
| Logic cells (ICESTORM_LC) | 3473 (66 %) | 5280 |
| (Yosys: SB_LUT4 / FF / SB_CARRY) | 2262 / 1982 / 675 | |
| EBR (SB_RAM40_4K) | 16 (53 %): 512-record FIFO | 30 |
| SPRAM | 0 | 4 |
| PLL | 0 | 1 |
| HFOSC | 1 | 1 |
| Global buffers | 8 (100 %): clocks plus promoted async resets | 8 |
| IO | 25 | 39 |

`build/top.bin` is 104 090 bytes.

## Build and test

Tools: Yosys, nextpnr-ice40, icestorm (icepack, icetime), iverilog,
optionally Verilator. The Makefile puts `~/.local/oss-cad-suite/bin` first on
PATH if it exists. Install the [YosysHQ oss-cad-suite](https://github.com/YosysHQ/oss-cad-suite-build/releases)
by unpacking the tarball for your platform into `~/.local/`; no root is
needed.

```sh
make test                  # all testbenches (use -j6: tb_display takes a few minutes)
make                       # synth + pnr + pack + timing summary -> build/top.bin
make BUILD_ID=0x1a2b3c4d   # explicit build id (default: git short hash)
make timing                # Fmax per clock + utilisation (+ icetime estimate)
make lint                  # verilator --lint-only
make SEED=7                # different placement seed
```

`BUILD_ID` is injected with `chparam` at synthesis. `build/build_id.txt` records it.

Testbenches and what they cover:

| Testbench | Covers |
|---|---|
| `tb_regs` | SPI read/write, ID / ABI / BUILD_ID / TICK_HZ, SCRATCH patterns, RO and unknown addresses, CONTROL bit 7 self-clear, tick snapshot coherency across a 2^32 carry, TICK_HI latch, aborted frames, slow SCK |
| `tb_capture` | PPS count/tick/period/latency, pps_seen/pps_recent, trigger rising-only and both edges, record fields and per-type sequence, coincident PPS + trigger, burst and partial FIFO reads, empty FIFO, 522-event overflow, overflow_before, sequence gap, clear_overflow |
| `tb_display` | word = 0 at PPS with pps_align, tick-by-tick rate from PHASE_INC, hold at 0xFFFF (fast inc), holdover catch-up, slow inc, PHASE_ADJ ±1 LSB and arbitrary values, pattern and walking one, blanking / LED_OE_N rules, loss of validity without PPS, PHASE_INC = 0 |
| `tb_trigout` | one-shot start tick and width, periodic start ticks and widths, type-4 records, width 0 -> 1, period 2, disable, armed-while-disabled, past target, re-arm |
| `tb_safety` | watchdog expiry timing, forced-off enables, masking until kick, OCXO stop -> safe outputs while the clock is stopped, SPI without OCXO, recovery and timebase restart, wrong-frequency OCXO |
| `tb_pll` | `USE_PLL=1` variant: 80 MHz TICK_HZ and rate, lock reporting, capture latency, exact trigger-out, loss of lock |

The testbenches use a shortened "second" (4 000 or 100 000 ticks) and scaled
watchdog and OCXO-window parameters so the suite runs in minutes. The RTL is
identical to the build.

## Loading the bitstream from the ESP32 (SRAM configuration)

There is no configuration flash on module v1. The ESP application embeds
`build/top.bin` and configures the FPGA's volatile SRAM on every boot, using the
Affogato `ice40` component (`fpga_loader_load_from_rom`). See the
integration notes in
[`affogato.md`](../boards/gps-time-calibrator/docs/integration/affogato.md).

1. Keep switched loads off. LED_OE_N is pulled high by R140 while the FPGA is
   unconfigured.
2. Drive CRESET_N (ESP GPIO36) low and the FSPI CS low, then release CRESET_N
   with CS still low. The iCE40 enters SPI-slave configuration on the same pins
   used later at runtime (FSPI_CLK 15, FSPI_MOSI 17 -> SPI_SI, FSPI_MISO 14 ->
   SPI_SO, FSPI_CS 16 -> SPI_SS).
3. Wait at least 1200 µs (UP5K configuration-memory clear). Use a guaranteed delay,
   not `vTaskDelay(2 ms)` at a coarse tick. Then clock out `top.bin`, MSB
   first, followed by at least 49 dummy clocks.
4. Wait for CDONE (GPIO37) high with a timeout. Treat any earlier transfer
   error as a failure even if CDONE rises.
5. Reconfigure FSPI for runtime: **mode 0, ≤ 10 MHz**, CS active low. Read `ID`
   (`0x4743414C`) and `ABI_VERSION` (refuse on a major mismatch), check
   `BUILD_ID` against the value the app was built with, run the SCRATCH
   patterns, and start kicking `WATCHDOG` at least every 500 ms.
6. Follow the bring-up sequence in the ABI. Wait for `ocxo_ok && pll_locked`,
   then two PPS. Set `PHASE_INC = round(2^48 / PPS_PERIOD)`, then
   `CONTROL = display_enable | mode 1 | pps_align` (`0x43`). `LED_OE_N` goes low
   only once `display_valid` is set.

Ship the app and `top.bin` as one versioned unit: same `BUILD_ID`, same
`ABI_VERSION`.

## Safe-output guarantees

- **Configuration / reset:** `LED_OE_N` is high (register 0 at power-up,
  inverted), and `LED_BITS` and `TRIGGER_OUT` are 0.
- `LED_OE_N` is low only for `display_enable && display_valid &&
  !watchdog_expired && timebase running`. It is registered in the always-on
  domain.
- **Watchdog (2 s without a `WATCHDOG` write):** display_enable and
  trig_out_enable are cleared, the outputs go blank/low and the scheduler disarms.
- **OCXO loss, wrong OCXO frequency, or PLL loss:** the timebase is reset
  asynchronously, `TRIGGER_OUT` and `LED_BITS` go to 0, and `LED_OE_N` goes high.
- No pull-ups or pull-downs are enabled on GPS_PPS (ball 35) or any other
  used input (`PULLUP=0`). The iCE40 has no pull-downs at all.
