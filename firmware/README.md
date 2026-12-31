# StratumZero firmware (Rust, ESP32-S2)

Firmware for the StratumZero carrier (`boards/stratumzero`,
RFC v1) with the **ESP32-S2FH4 + iCE40UP5K-SG48 module v1**. It sequences the
power domains, configures the iCE40 from flash, configures the MAX-M10S, disciplines
time from PPS + OCXO ticks, timestamps trigger edges, drives the optical display and
OLED, and serves a web UI, a JSON HTTP API, Server-Sent Events and NTP.

Status: **not run on hardware yet** (beta boards arrive later). Everything below
that says "verified" was verified on the host and in the Espressif emulator
against software models of the board; see [Bring-up risks](#beta-bring-up-checklist-and-open-risks).

## Contents

- [Architecture](#architecture)
- [Build, test, flash](#build-test-flash)
- [Emulation](#emulation)
- [HTTP API reference](#http-api-reference)
- [NTP](#ntp)
- [Memory and flash budget](#memory-and-flash-budget)
- [Beta bring-up checklist and open risks](#beta-bring-up-checklist-and-open-risks)

## Architecture

### std vs no_std

**std on ESP-IDF** (`esp-idf-svc` 0.53 / ESP-IDF v5.5.5) was chosen over
`esp-hal` + embassy:

- Wi-Fi STA/AP, WPA2/WPA3, DHCP, lwIP sockets, NVS and OTA/rollback are the
  mature, Espressif-maintained ESP-IDF components; the ESP32-S2 Wi-Fi support in
  the `no_std` stack is less exercised, and OTA rollback would have to be rebuilt.
- `std::net` + `std::thread` let the **same** HTTP/SSE/NTP code run on the
  device and on Linux (host simulator), so the network services are tested on
  the host before they ever reach the chip.
- The partition/rollback plan in `integration/affogato.md` is an ESP-IDF plan.
- Cost: ~1.3 MB app image and ~100 KB of IRAM/DRAM for IDF + Wi-Fi; both fit
  (see [budget](#memory-and-flash-budget)). Timing-critical work is in the FPGA,
  so FreeRTOS latency never sets a timestamp.

The timing logic itself is `no_std` (`stratumzero-core` builds for bare-metal targets),
so a later move to `esp-hal` would reuse it unchanged.

### Workspace

```
firmware/
├── Cargo.toml            host workspace: core, services, host-sim
├── core/                 stratumzero-core: no_std + alloc, all logic, 82 host tests
│   ├── data/m10-startup-commands.json   copy of the board's receiver profile (test oracle)
│   └── src/
│       ├── ubx.rs        UBX framing/parser (UBX+NMEA interleaved), NAV-PVT, NAV-TIMEGPS,
│       │                 NAV-TIMEUTC, NAV-TIMELS, TIM-TP, TIM-TM2, ACK/NAK, MON-VER, CFG-VAL*
│       ├── m10.rs        startup profile; test regenerates every frame of the JSON byte-for-byte
│       ├── gps.rs        configuration transaction: MON-VER probe, one VALSET at a time,
│       │                 ACK + VALGET readback, 115200 switch with deterministic fallback
│       ├── nmea.rs       minimal RMC/GGA fallback (status only)
│       ├── gpstime.rs    GPS/UTC/Unix/NTP in integer ns, explicit leap seconds (23:59:60)
│       ├── timemodel.rs  PPS/OCXO discipline, TIM-TP epoch association, tick <-> GPS
│       │                 interpolation/extrapolation/holdover, host-clock map
│       ├── fpga.rs       ABI v1.0 register client over a SpiTransport trait
│       ├── ice40.rs      SRAM configuration loader (Affogato port with the review fixes)
│       ├── power.rs      bring-up state machine (SAFE ... RUN, named faults)
│       ├── pd.rs         HUSB238 decode/qualification (read-only), eFuse current
│       ├── events.rs     FPGA FIFO records + TIM-TM2 join (count + time, never "latest")
│       ├── session.rs    calibration capture sessions
│       ├── ntp.rs        NTPv4 codec and server policy
│       ├── display.rs    MCP4725 brightness, optical word
│       ├── oled.rs       SSD1315 init sequence, framebuffer, 5x7 font
│       ├── app.rs        orchestrator (one `poll()` per 10 ms)
│       ├── api.rs        JSON API (transport independent)
│       └── sim/          board / receiver / gateware models used by tests, host-sim, emulator
├── services/             stratumzero-services (std): runtime loop, HTTP/SSE/long-poll server,
│   └── assets/index.html  NTP server, embedded single-page UI (no external resources)
├── host-sim/             stratumzero-sim: the full app on Linux against the simulated board
├── device/               stratumzero-device: ESP32-S2 binary (separate workspace: esp toolchain,
│   ├── src/board.rs       build-std); raw ESP-IDF drivers for every carrier pin
│   ├── src/wifi.rs        STA + fallback AP + provisioning
│   ├── build.rs           embeds ../../gateware/build/top.bin (or a placeholder)
│   ├── sdkconfig.defaults[.esp32s2|.esp32s3]
│   └── partitions_4mb.csv copy of the proposed integration table
├── scripts/              setup, build, test, emulator and smoke-test scripts
└── docs/emulation.md     emulator research and results
```

### Runtime structure (device)

| Thread | Stack | Job |
|---|---|---|
| main | 16 KB | BOOT_SAFE pin latch, then the 10 ms control loop: owns every bus (FPGA SPI, PD + OLED I2C, GPS UART, ADC) |
| wifi | 8 KB | STA from NVS/build defaults, fallback AP, reconnect, full TX power |
| http | 6 KB + ≤3 × 12 KB workers | UI, JSON API, long-poll, one SSE stream |
| ntp | 6 KB | UDP/123 |

API handlers only edit request fields in the shared `App` (behind a mutex);
all hardware access happens in `App::poll`, so the FPGA watchdog is kicked from
exactly one place (every 250 ms; the FPGA blanks/disarms after 2 s).

### Bring-up state machine

Implemented in `core/src/power.rs` as a pure function of measured inputs, applied
by `app.rs` in a safe order. Observed sequence (emulator and host):

```
SAFE -> WAIT_POWER -> FPGA_SAFE -> POWER_AUTHORIZED -> LOAD_ON -> GPS_ON -> OCXO_WARMING -> TIME_ACQUIRE -> RUN
```

| State | Entry actions / exit condition | Timeout / fault |
|---|---|---|
| SAFE | GPIO4/5/6 driven low *before* becoming outputs; CRESET_N low; GPIO43/44, GPIO1/2 hi-Z; GPIO42 open-drain released; GPIO35/40 inputs without pulls | — |
| WAIT_POWER | HUSB238 readable (I2C 0x08, double reads) | 5 s → `pd_unreadable` (auto-recovers) |
| FPGA_SAFE | load bitstream with switched rails **off**; CONTROL = 0; ID, ABI major, SCRATCH patterns; watchdog kicked | load/ABI failure → `fpga_load` / `fpga_abi` |
| POWER_AUTHORIZED | 3 stable samples of a 5 V contract at 1.5 A or more (attached) ≥100 ms apart | blocks (low-load diagnostics) |
| LOAD_ON | GPIO4 = 1; after 30 ms ramp + 50 ms settle: OLED/DAC bus enabled, idle current < 0.5 A | `load_rail_anomaly` |
| GPS_ON | GPIO6 = 1, UART stays hi-Z for 1 s, then 38400 + configuration transaction; retries pulse GPIO42 low 5 ms | 3 × 21 s → `gps_no_response` |
| OCXO_WARMING | GPIO5 = 1; requires `ocxo_ok && pll_locked` within 2 s, then 180 s warm-up | `ocxo_no_clock` |
| TIME_ACQUIRE | ≥10 consecutive good PPS intervals, TIM-TP association confirmed 3×, NAV-PVT valid + fully resolved, leap seconds known | blocks |
| RUN | calibrated display (time mode) and trigger output allowed | loses qualification → TIME_ACQUIRE (blank); clock loss > 2 s → OCXO_WARMING |

Global guards: PD > 5 V (`pd_over_voltage`), detach/downgrade (`pd_lost`, auto
retry after 2 s of stable contract), switched current > 1.0 A (`over_current`,
latched), FPGA link/watchdog failure (`fpga_lost`, latched). Every fault applies
the shutdown order from the integration README: blank and disarm (CONTROL) →
GPS UART detached and GPIO43 hi-Z → RESET released → GPIO6 low → time marked
invalid → GPIO5 low → display bus hi-Z → GPIO4 low. Latched faults clear with
`POST /api/power {"action":"clear_fault"}`. Test patterns (pattern/walk) are
allowed from OCXO_WARMING on and labelled `UNCALIBRATED TEST PATTERN`.

The firmware **never writes the HUSB238** (no selection/GO registers); there is
no code path that can request more than 5 V.

### Timing model

- The FPGA counts OCXO ticks (`TICK_HZ` read from the gateware: **10 MHz** on RFC v1,
  see `gateware/ABI-NOTES.md`); every PPS and trigger edge is a FIFO record.
- **Epoch association**: TIM-TP names the *next* pulse. When it is processed,
  the firmware reads `TICK` and `PPS_COUNT`/`PPS_TICK`; if the latest PPS was < 0.9 s
  earlier, `gps_second = PPS_COUNT + 1 + ...` gives an offset candidate, otherwise
  the message is counted as ambiguous (±1 s risk under UART delay) and ignored.
  The offset must agree 3× before time is declared; 3 consecutive contradictions
  re-associate and bump a **generation** that marks a discontinuity.
- **Interpolation**: events between PPS anchors C0/C1 get
  `epoch(C0) + (Cevent − C0)/(C1 − C0)` exactly (integer arithmetic); later events
  are extrapolated with the least-squares tick rate over the last 64 PPS and are
  refined automatically once the next PPS arrives (`final: true`).
- **Uncertainty** = √(tick² + PPS-jitter² + receiver tAcc²), plus rate
  uncertainty × age (+ aging term) when extrapolating/holdover, plus the ESP
  clock map error for "now" queries.
- **Gateware latency**: input captures record the counter 2 ticks after the edge
  (unbiased edge = tick − 1.5, `fpga::INPUT_CAPTURE_LATENCY_TICKS`); trigger-out
  fires exactly at `TRIG_OUT_AT`. The model works in input-capture tick space and
  shifts output ticks by 1.5 when scheduling and timestamping type-4 records.
  The coordinator note says "subtract 2"; 1.5 is the unbiased value from ABI-NOTES
  (the edge lies in [c−2, c−1)); either way it cancels for input-vs-PPS times and
  only affects trigger-out (50 ns difference) — confirm on the bench.
- **qErr** from TIM-TP is logged (`/api/gps`, `time.model.last_q_err_ps`) but
  **not applied** until its sign convention is verified against a reference.
- **Display**: `PHASE_INC = round(2^48 / ticks_per_second)` is rewritten after each
  PPS from the filtered rate; `pps_align` re-zeroes the phase every second. In
  holdover the calibrated display is blanked (RUN → TIME_ACQUIRE), so no
  `PHASE_ADJ` holdover correction is applied yet.
- **Joins with TIM-TM2**: matched by the learned constant
  `(fpga_rise_seq − tm2_count) mod 2^16` **and** time coincidence (±100 µs).
  Decimation (M10S reports only the last edge per epoch) is reported as
  `skipped_edges`; FIFO overflow forgets the count offset.

### FPGA loading

`core/src/ice40.rs` ports Affogato's `fpga_loader.c` sequence (TN1248) with the
fixes from `integration/affogato.md`: guaranteed ≥1200 µs post-reset delay
(`esp_rom_delay_us`, not a FreeRTOS tick), CDONE must be low after reset and high
after the stream (timeouts), the first error is preserved, every failure leaves
CS high and CRESET_N low, the image is validated (size, `7EAA997E` sync) and its
CRC-32 is reported. On the device the runtime SPI device (mode 0, 1 MHz, CS
GPIO10) is removed, a mode-3 10 MHz half-duplex device with manual CS is used for
configuration, then the runtime device is re-added.

The bitstream is embedded by `device/build.rs` from `$SZ_BITSTREAM`, else
`../gateware/build/top.bin` (currently found: 104,090 bytes), else an empty
placeholder (FPGA_SAFE then faults on hardware with `fpga_load`; the simulator
accepts it). `--features require-bitstream` makes a missing image a build error.

## Build, test, flash

One-time tools (user space, no sudo):

```bash
firmware/scripts/setup_tools.sh   # espup (Xtensa Rust), ldproxy, espflash, esp-emu, Espressif QEMU
```

ESP-IDF v5.5.5 and its toolchain are fetched by `esp-idf-sys` on the first device
build into `~/.espressif` (~4 minutes on this host).

| Task | Command | Result on this host (aarch64 Linux) |
|---|---|---|
| Host tests | `scripts/test_host.sh` (`cargo test --workspace`) | **82 passed** |
| Lint | `cargo clippy --workspace --all-targets` | 0 warnings |
| no_std check | `cargo build -p stratumzero-core --target thumbv7em-none-eabihf` | builds |
| Host simulator + smoke | `scripts/host_smoke.sh` | **30/30 checks** |
| ESP32-S2 firmware | `scripts/build_device.sh` | builds; app image 1,305,344 B (66 % of a 1.875 MB OTA slot) |
| Emulator image + smoke | `scripts/emu_build.sh && scripts/emu_smoke.sh` | **27/27 checks** in esp-emu |

`scripts/build_device.sh` writes `build/stratumzero-esp32s2-app.bin` (app only),
`build/stratumzero-esp32s2-merged.bin` (bootloader + partition table + app at their
offsets) and `build/stratumzero-esp32s2.elf`. Manual equivalent:

```bash
. firmware/scripts/env.sh && cd firmware/device
MCU=esp32s2 cargo build --release --target xtensa-esp32s2-espidf
```

### Flashing (documented, never run by these scripts)

The carrier has no BOOT/RESET buttons: first flash on the programming carrier.
Console is native USB CDC (UART0 pins are the GPS link). Use `esptool`, not
`espflash`: espflash raises DTR/RTS on every connect, its stub times out on the
S2's USB-OTG ROM, and the ROM then stops answering until a manual reset.

```bash
cd firmware/build
# First flash: SW1=BOOT, tap RESET. Full image (erases NVS, so Wi-Fi credentials too):
esptool.py --chip esp32s2 -p /dev/cu.usbmodem* --before no_reset --after no_reset \
  write_flash 0x0 stratumzero-esp32s2-merged.bin
# Then SW1=RUN, tap RESET.
```

Once the board runs an OTA-capable build, update it over Wi-Fi and skip USB entirely:

```bash
scripts/build_device.sh --require-bitstream    # SZ_FEATURES=bench for a board without the OCXO
scripts/ota.sh <board-ip>                      # streams build/stratumzero-esp32s2-app.bin, waits for the reboot
```

The upload must be the app image (not the merged one) and contain this firmware's
marker string. The new image boots pending-verify and confirms itself once the
network is up; otherwise the bootloader rolls back to the previous slot.

Over USB, no buttons are needed after the first flash. Pulse RTS low with DTR high on the app's
console and the firmware reboots into the ROM bootloader. The port re-enumerates,
often under a new name. Then write the app only (`nvs` at 0x9000 is untouched)
and hard-reset back into it:

```bash
python3 -c 'import serial,sys,time; p=serial.Serial(sys.argv[1]); p.dtr=0; p.rts=1; time.sleep(.1); p.dtr=1; p.rts=0; time.sleep(.1)' /dev/cu.usbmodem*
sleep 3
esptool.py --chip esp32s2 -p /dev/cu.usbmodem* --before no_reset --after hard_reset \
  write_flash 0x10000 stratumzero-esp32s2-app.bin
```

Opening the console port on macOS asserts DTR/RTS, which the firmware takes as
a reset request. Read the console with DTR/RTS held low (pyserial: set
`dtr = rts = False` before `open()`); even then the first open can reboot it.

The app re-applies the S2 ROM USB descriptor patch first thing in `main()`.
Without it, `rom_usb_curr_desc` keeps pointing into the 2nd-stage bootloader's
DRAM, which the app reclaims as heap. Enumeration then reads garbage, and the
ROM USB ISR faults (`LoadProhibited` in `usb_dc_ep_write`).

Wi-Fi credentials: build-time defaults `SZ_WIFI_SSID`/`SZ_WIFI_PASS`
(environment at build), or provision at runtime (below). Without credentials, or
if the station fails 3×, the device starts AP `StratumZero-xxxxxx` (WPA2, password
`stratumzero` or `$SZ_AP_PASS` at build) at 192.168.71.1.

## Emulation

Summary (details and sources in [docs/emulation.md](docs/emulation.md)):

- Espressif's new full-system emulator **esp-emu** (`espressif/esp-emulator`,
  v0.50.0, Rust, Linux arm64 build installed to `~/.local/bin/esp-emu`) models
  CPU, Wi-Fi soft AP (WPA2/WPA3 + DHCP), slirp networking with host port
  forwards, UART (+UART1 TCP side channel), I2C register stubs, SPI flash, GPIO,
  timers, crypto. **It does not support ESP32-S2** (chips: C3, C5, C6, H2, P4, S3,
  S31). Espressif QEMU (esp-develop-9.2.2-20260417, installed in
  `~/.local/opt/esp-qemu`) supports only `esp32` and `esp32s3` Xtensa machines
  (no S2 either, and no Wi-Fi).
- Substitute used: the **same firmware crate built for ESP32-S3** (also Xtensa
  LX7, same ESP-IDF version and APIs) with `--features sim`, which swaps the
  carrier HAL for the simulated board (gateware register model answering the real
  SPI ABI byte stream, UBX-level receiver, HUSB238, eFuse monitor, OLED/DAC,
  trigger loopback). Everything above the HAL — the core, Wi-Fi, HTTP/SSE, NTP,
  NVS — is the code that runs on the S2.
- Verified in esp-emu: boot, Wi-Fi STA join of the emulator's AP (WPA3-SAE), DHCP
  (192.168.4.2), HTTP via `hostfwd` tcp 18080→80, NTP via `hostfwd` udp 12300→123,
  full bring-up to RUN, API/long-poll/SSE/trigger/session/NTP smoke test.

```bash
scripts/emu_build.sh     # MCU=esp32s3 --features sim, creds myssid/mypassword
scripts/emu_run.sh       # interactive: UI at http://127.0.0.1:18080/
scripts/emu_smoke.sh     # automated: boots, waits for HTTP, runs smoke_test.py
```

The simulated board in the emulator has no wall clock: its GPS epoch is the
build time, so the NTP offset against the host is large by design (the host
simulator, which seeds from the host clock, checks NTP offset < 0.25 s; measured
+0.07 ms).

Host simulator (no emulator, full app on Linux):

```bash
scripts/run_host_sim.sh --http 8080 --ntp 12300 --warmup-s 10   # http://127.0.0.1:8080/
```

## HTTP API reference

Base `http://<device>/` (port 80; emulator `127.0.0.1:18080`, host-sim
`127.0.0.1:8080`). JSON in/out, `Access-Control-Allow-Origin: *`,
`Connection: close`, bodies ≤ 8 KiB. Errors: `{"error": "..."}` with 400
(bad input), 404, 409 (state does not allow it), 413, 422 (late/out of range),
503 (too many connections). Times: `gps_ns` = ns since 1980-01-06 GPS epoch
(continuous), `unix_ns` = UTC Unix ns, `utc` = RFC 3339 with 9 decimals
(`23:59:60` during an inserted leap second). `seq` cursors are per log and start at 1.

### GET /api/status

Everything at once (for dashboards and the validation logger).

```bash
curl -s http://DEV/api/status | jq '{state,fault,blocked,calibrated}'
```

Fields: `firmware`, `hardware`, `simulated`, `uptime_s`, `state`
(`SAFE|WAIT_POWER|FPGA_SAFE|POWER_AUTHORIZED|LOAD_ON|GPS_ON|OCXO_WARMING|TIME_ACQUIRE|RUN|FAULT|SHUTDOWN`),
`fault` (`pd_unreadable|pd_lost|pd_over_voltage|fpga_load|fpga_abi|fpga_lost|over_current|load_rail_anomaly|gps_no_response|ocxo_no_clock|null`),
`blocked` (human reason), `calibrated` (state == RUN), `transitions[]`
(`at_ms, from, to, fault, reason`), `power{pd{raw{status0,status1,src_pdo_5v},attached,voltage_mv,current_ma,response,...}, pd_authorized, switched_current_a, switched_current_mv, switched_current_peak_a, enables{load_en,gps_en,ocxo_en,display_bus,gps_uart,gps_reset,...}, warmup_elapsed_s, unmeasured}`,
`fpga{ready, load{Ok{bytes,crc32}|Err}, info{id,abi_version,build_id,tick_hz}, comm_ok, status{ocxo_ok,pll_locked,pps_seen,fifo_overflow,display_valid,watchdog_expired,pps_recent,raw}, control{...}, records, fifo_overflows, pps{count,tick,period}, trig_count, phase_inc, display_word, bitstream_bytes, bitstream_crc32}`,
`gps{configured, config_phase, config_failure, baud, mon_ver{sw_version,hw_version,extensions}, fix_type, num_sv, time_valid, last_rx_age_s, frames, parser{ubx_frames,nmea_sentences,checksum_errors,oversize,discarded_bytes}}`,
`time{lock(no_pps|unassociated|locked|holdover), utc, uncertainty_ns, leap_seconds, leap_pending, qualified, mono_map_residual_us, model{nominal_hz,est_hz,freq_offset_ppb,freq_sigma_ppb,jitter_rms_ns,last_period_ticks,consecutive_good,total_pps,rejected_intervals,missed_pps,ambiguous_tp,assoc_agree,offset,generation,anchors,last_q_err_ps,receiver_tacc_ns}}`,
`display{...}` (as GET /api/display), `trigger{in, out, esp_isr_count}`, `pps_isr{count,last_us}`, `session`, `network`, `loop{count,max_us}`.

### GET /api/time

```bash
curl -s http://DEV/api/time
# {"valid":true,"calibrated":true,"utc":"2026-10-20T21:27:25.774177996Z","unix_ns":1792531645774177996,
#  "unix_s":1792531645.774178,"leap_second_now":false,"gps_ns":1476566863774177996,"gps_week":2441,
#  "gps_tow_s":250063.774177996,"uncertainty_ns":4637.4,"method":"extrapolated","lock":"locked",
#  "leap_seconds":18,"ntp_leap_indicator":0,"state":"RUN","mono_us":48774178}
```

"Now" as seen by the ESP when the request was handled; `uncertainty_ns` includes
the ESP clock interpolation (~µs). Precise external timing should use trigger
input/output, not HTTP latency. `valid:false` (+ `blocked`) before time is known.

### GET /api/gps

Latest receiver messages: `nav_pvt{itow_ms,year,month,day,hour,min,sec,valid,t_acc_ns,nano,fix_type,flags,flags2,num_sv,lon_e7,lat_e7,height_mm,hmsl_mm,h_acc_mm,v_acc_mm,p_dop_e2}`,
`nav_pvt_age_s`, `nav_pvt_utc`, `lat_deg`, `lon_deg`, `tim_tp{tow_ms,tow_sub_ms,q_err_ps,week,flags,ref_info}`,
`tim_tp_age_s`, `tim_tp_next_pulse_utc`, `q_err_applied:false`, `nav_timegps`,
`nav_timeutc`, `nav_timels`, `configuration` (transaction state, MON-VER, `cal[]`
with `CFG-TP-ANT_CABLEDELAY`/`CFG-TP-USER_DELAY_TP1` as read), `nmea`, `parser`,
`tm2_messages`. Raw frames: `GET /api/gps/raw?since=N` →
`{next, frames[{seq,rx_us,class,id,payload_hex}]}` (TIM-*, NAV-PVT, NAV-TIMEGPS, NAV-TIMELS).
`POST /api/gps/reconfigure` reruns the configuration transaction.

### GET /api/timemarks?since=N&limit=M&wait=S

TIM-TM2 messages joined with FPGA rising-edge records. `wait` (s, ≤ 25) long-polls
until a mark with `seq >= since` exists. `limit` defaults to 16, max 32 per request:
page with `since=<next>` (responses are built in RAM on a ~25 KB-free heap).

```bash
curl -s "http://DEV/api/timemarks?since=0&limit=5"
next=$(curl -s "http://DEV/api/timemarks?since=0&limit=0" | jq .next)
curl -s "http://DEV/api/timemarks?since=$next&wait=20"     # blocks until the next mark
```

Response `{next, first, evicted, join{matched,matched_by_count,unmatched,count_mismatch,no_valid_time,count_offset}, timemarks[]}`; each mark:
`seq, rx_us, status (matched|matched_by_count|unmatched|count_mismatch|no_valid_time), channel, flags, time_base (receiver|gnss|utc), time_valid, new_rising, new_falling, count, skipped_edges, rising{week,tow_ms,sub_ns,gps_ns,utc}, falling{...}, acc_est_ns, fpga{seq,tick,gps_ns,utc,delta_ns}`
(`delta_ns` = FPGA − receiver).

### GET /api/stream (Server-Sent Events)

```bash
curl -N "http://DEV/api/stream?since=0"            # timemark events
curl -N "http://DEV/api/stream?events=1"           # + every FPGA record ("fpga" events)
```

`event: timemark` / `event: fpga`, `id:` = seq (FPGA ids prefixed `e`), `data:` =
the same JSON as the list endpoints; `: keepalive` comment every 15 s. One stream
at a time on the device.

### GET /api/events?since=N&limit=M&type=T&wait=S

All FPGA FIFO records (PPS, trigger in, trigger out). `limit` defaults to 32, max 48;
page with `since=<next>`.
`type` ∈ `pps|trig_rise|trig_fall|trig_out`. Response
`{next, first, evicted, fifo_overflows, events[]}`; each event:
`seq, type, fpga_seq (24-bit per type; gaps = FIFO losses), flags, overflow_before, tick, pps_count, gps_ns, utc, uncertainty_ns, method (interpolated|extrapolated|holdover), final, time_status (interpolated|provisional|relative), drained_us`.

```bash
curl -s "http://DEV/api/events?type=trig_rise&since=0&limit=20" | jq '.events[] | [.fpga_seq,.utc,.uncertainty_ns]'
```

### POST /api/trigger/out, GET /api/trigger/out, DELETE /api/trigger/out

Schedules hardware output pulses on J7 in FPGA tick space. Target (one of):
`at`/`start` (RFC 3339 UTC or `"next"` = next whole second ≥ 50 ms ahead),
`at_unix_ns`, `at_gps_ns`, `in_ms`; optional `offset_ns` added to `at`/`start`.
Width/period: `width_us`/`width_ns` (default 1000 µs), `period_us`/`period_ns`
(0 = one-shot), `count` (periodic only; firmware disarms after N starts, may
overshoot by one period), `allow_uncalibrated` (test pulses outside RUN).
Rejected: in the past or < 50 ms ahead (422), > 24 h ahead (422), not RUN (409).

```bash
# 1 PPS train at UTC second + 0, 10 ms wide (validation plan form)
curl -s -XPOST http://DEV/api/trigger/out -d '{"start":"next","offset_ns":0,"width_ns":1e7,"period_ns":1e9}'
# one pulse at an absolute UTC time
curl -s -XPOST http://DEV/api/trigger/out -d '{"at":"2026-10-20T12:00:05.250Z","width_us":100}'
curl -s -XDELETE http://DEV/api/trigger/out
```

Response 202: `{scheduled{at_tick,at_gps_ns,width_ticks,period_ticks,count,uncalibrated_ok}, at_utc, calibrated, lead_ms}`.
Each started pulse appears as a `trig_out` event; with a J7→J6 loopback cable the
input capture appears as `trig_rise`/`trig_fall`.

`POST /api/trigger/in {"enabled":true,"both_edges":true}` controls FPGA capture
(default: enabled, both edges). Input capture needs +3V3_GPS (U7 translator).

### GET/POST /api/display

```bash
curl -s -XPOST http://DEV/api/display -d '{"mode":"walk"}'
curl -s -XPOST http://DEV/api/display -d '{"mode":"pattern","pattern":"0xFFFF","brightness_pct":20}'
curl -s -XPOST http://DEV/api/display -d '{"mode":"time","led_vdd":3.8,"oled":false}'
curl -s -XPOST http://DEV/api/display -d '{"tz_mode":"local","utc_offset_min":-480}'
```

Fields: `mode` (`time|pattern|walk|blank`), `code` (`binary`, the default, or `gray`:
the time word as its reflected Gray code; 409 if the FPGA image predates ABI 1.1,
see `gray_supported` in the response), `pattern` (int or hex string),
`brightness_pct` (0–100, linear in LED_VDD) **or** `dac_code` (0–4095, 0 brightest)
**or** `led_vdd` (2.89–4.67 V), `oled` (bool), `oled_contrast` (0–255),
`oled_mode` (`clock`, the default large `hh:mm:ss` with rotating status rows, or `stack`,
`hh:mm:ss` in small text sixteen times; not saved across a restart), `pps_align` (bool),
`tz_mode` (`utc`, the default, or `local`), and `utc_offset_min` (integer minutes from UTC,
`-720..=840`, i.e. `UTC-12:00` through `UTC+14:00`). `tz_mode` and `utc_offset_min` are
persisted in NVS (`"sz_disp"` / `"tz_v1"`) so they survive reboots and OTA updates.
Switching `tz_mode` back to `"utc"` preserves the saved `utc_offset_min`; sending
`utc_offset_min` alone selects `"local"` when non-zero (or `"utc"` when `0`).
Timezone offset affects only the OLED civil clock/date/status label and the Web UI
header clock; the 16-bit fractional-second LED bar, NTP server, trigger timestamps,
and JSON logs remain strictly UTC/GPS. Response adds `dac_applied`, `led_vdd`,
`fpga_display_enabled`, `calibrated_display`, `label`, `active_utc_offset_min`,
and `tz_label`. Brightness changes are a single DAC fast write; the LEDs
are not blanked (a blank around the write was a visible flicker on every step). Time mode lights only in RUN; patterns from
OCXO_WARMING on.

### POST /api/calibration/session, GET /api/calibration/session[?id=N&offset=K&limit=L]

```bash
curl -s -XPOST http://DEV/api/calibration/session -d '{"action":"start","label":"C920 @120fps","edges":"rising","camera":"C920","exposure_us":100}'
# ... trigger the camera / device under test ...
curl -s -XPOST http://DEV/api/calibration/session -d '{"action":"stop"}' > session.json
```

`start` fields: `name` or `label`, `edges` (`rising|falling|both`), `max_events`
(≤ 128 on the device; the buffer is reserved in full at start); all other fields are
stored verbatim as `meta` (≤ 1 KiB). Response 201 `{id, calibrated, max_events}`;
409 if one is active; 503 `no_memory` if the buffer cannot be reserved (lower
`max_events`). Starting a session frees the previous one's records.
`stop`/GET return `{id, name, edges, active, started_uptime_s, stopped_uptime_s,
calibrated (RUN for the whole session), complete, discontinuities, fifo_overflow,
truncated, pending_refinement, meta, firmware, fpga_build, fpga_abi,
bitstream_crc32, dac_code, led_vdd, tick_hz, count, offset, next_offset,
events[{index, edge, fpga_seq, tick, gps_ns, utc, unix_ns, uncertainty_ns, method,
final}]}`. `events` is one page: `stop` returns events 0..32. GET with `offset`
(default 0) and `limit` (default 32, max 48), then follow `next_offset` until it is
`null`:

```bash
o=0; while [ "$o" != null ]; do curl -s "http://DEV/api/calibration/session?offset=$o" > page_$o.json; o=$(jq .next_offset page_$o.json); done
```
 Events that were
extrapolated when captured become `final` (interpolated) after the next PPS; GET
the session again a second after stopping to collect the refined values.

### Other endpoints

| Endpoint | Purpose |
|---|---|
| `POST /api/power {"action":"clear_fault"\|"shutdown"\|"start"}` | latched fault reset; ordered shutdown (before OTA / reconfiguration); restart sequencing |
| `GET /api/log` | last log lines and state transitions |
| `GET /api/oled` | ASCII render of the OLED frame (text/plain) |
| `GET /api/wifi`, `POST /api/wifi {"ssid":"..","password":".."}`, `{"remove":".."}`, `{"clear":true}` | saved networks, up to 4: add (or update a password), remove one, forget all. Each connect joins the strongest saved network in range. Reboots to apply only when not already on a station network; `"reboot":true/false` overrides (device only) |
| `GET /api/system` | heap free/min/largest block, NTP counters, chip, CPU MHz, last reset reason (device only) |
| `GET /api/ota`, `POST /api/ota` (raw app image body) | OTA: running/boot/last-invalid slots; stream `build/stratumzero-esp32s2-app.bin` into the inactive slot, verify, reboot (device only; `scripts/ota.sh HOST`) |
| `GET /api/coredump`, `GET /api/coredump/<n>`, `DELETE /api/coredump` | last panic's ELF core dump: presence/size, 2 KB chunk n as hex, erase (device only; decode with `esp-coredump info_corefile --core-format raw`) |
| `POST /api/system/reboot` | ordered shutdown, then restart (device only) |

## NTP

UDP/123 (emulator 12300, host-sim 12300 by default). Client-mode (3) requests
only; control/private modes are ignored (no amplification). The receive
timestamp is taken immediately after `recv_from`, before the application lock.

| Condition | LI | Stratum | Ref ID | Root dispersion |
|---|---|---|---|---|
| time locked or short holdover, uncertainty < 1 ms, leap count known | from NAV-TIMELS (1 = +1 s, 2 = −1 s, within the last 24 h) | 1 | `GPS` | model uncertainty + ESP clock map (≈ 2–20 µs) |
| otherwise | 3 (alarm) | 16 | `INIT` | ≥ 16 s |

Root delay is 0; precision −20 (≈ 1 µs). Reference timestamp = UTC of the last
PPS. Accuracy is dominated by Wi-Fi/lwIP latency (ms), not the timebase; it is
an auxiliary service. Host-sim measurement: offset +0.071 ms, delay 0.35 ms.

```bash
ntpdate -q DEV          # or: chronyd -Q "server DEV iburst"
python3 firmware/scripts/smoke_test.py --base http://DEV --ntp DEV:123   # includes an NTP query
```

## Memory and flash budget

ESP32-S2FH4: 4 MB flash, 320 KB SRAM, **no PSRAM**.

Flash (partition table `partitions_4mb.csv`, two 1.875 MB OTA slots): app image
**1,305,344 B (66 %)** including the 104,090 B bitstream; ~670 KB headroom per slot.

RAM (from the ELF, release build): IRAM 97.5 KB (carved from SRAM), `.data`
17.5 KB, `.bss` 19.5 KB → ≈ 165–175 KB heap at boot after cache reservations.

| Consumer | Estimate |
|---|---|
| Wi-Fi driver + lwIP (trimmed RX/TX buffers, no AMPDU) | 55–70 KB |
| Thread stacks (main 16, wifi 8, http 6, ntp 6, mon 3) | 39 KB |
| HTTP workers (≤ 3 × 12 KB, transient) + JSON build (~8 KB/req) | ≤ 60 KB peak |
| Rings: 192 events, 96 time marks, 12 raw frames, 48 log lines | ≈ 32 KB |
| Active session (≤ 300 events) | ≈ 24 KB |
| UART RX ring (8 KB), SPI DMA, I2C | ≈ 12 KB |

**Measured in the emulator (ESP32-S3 build, untrimmed S3 Wi-Fi buffers, AMPDU on):**
heap at boot ≈ 338 KB, `heap_free` 189,840 B after the smoke test, but
`heap_min_free` **71,912 B**, i.e. a peak consumption of ≈ 266 KB. That peak would
**not fit** the S2's ≈ 170 KB. Part of it is S3-only (larger default Wi-Fi/lwIP
buffers), but this is the top memory risk: profile on the S2 before beta use and
shrink HTTP worker stacks/count, ring sizes, the 8 KB UART ring, lwIP TCP windows
and the JSON status document if needed.

The estimate below leaves ≈ 20–40 KB free; three simultaneous heavy
requests during a full session is the tight case (503 is returned beyond 3
connections). **Measure on hardware** with `GET /api/system` (`heap_min_free`)
and the once-a-minute heap log; reduce `session_cap`/`events_cap` in
`device/src/main.rs` if needed. The emulator's ESP32-S3 has more SRAM, so its
heap numbers are not representative.

## Beta bring-up checklist and open risks

1. **Never run on hardware yet.** First boot on the programming carrier with
   only USB; watch `GET /api/status` / the USB console step through the states.
2. **GPIO43 back-power at boot**: the ROM drives U0TXD high before the app runs;
   `EspBoard::new()` releases it as the first app action, the bootloader log is
   off (`CONFIG_BOOTLOADER_LOG_LEVEL_NONE`), but scope GPS RXD during cold boot.
   Burning the UART print-control eFuse is an option (not done here).
3. **FPGA /OE and I2C back-power** while VIN_5V is off: firmware keeps GPIO1/2 hi-Z
   until LOAD_ON; the gateware's `LED_OE_N` drive while +3V3_LOGIC is off (R140)
   is a gateware/hardware item.
4. **ESP-IDF I2C/ADC/UART driver choices are untested on silicon**: new I2C master
   driver (100 kHz, external pull-ups only), ADC1_CH2 at 2.5 dB with line-fitting
   calibration (offset/gain must be calibrated against a meter;
   `CurrentCal` defaults are nominal 226.32 mV/A), UART1 on GPIO43/44 at 8 KB RX.
5. **HUSB238 decode** (`0x1A` = 5 V/3 A, attach bit 6 of PD_STATUS1) follows the
   integration README; confirm with a real source and a lower-current source.
6. **OCXO warm-up 180 s** is the provisional threshold; `pll_locked` in the 10 MHz
   build only means "timebase running".
7. **TIM-TP association** assumes TIM-TP is processed < 0.9 s after its PPS;
   check `time.model.ambiguous_tp` stays near 0 at 38400/115200 baud.
8. **Capture latency** (1.5 vs 2 ticks) and the display's 4–5 tick alignment lag
   need photodiode/scope calibration; delays are not compensated beyond the
   1.5-tick input/output alignment.
9. **qErr** is not applied; **PHASE_ADJ** holdover correction not implemented
   (display blanks instead).
10. **Memory headroom** is an estimate (see budget).
11. **OTA** (`POST /api/ota`, `scripts/ota.sh`) marks the new image valid
    once the network is up, not after the FPGA ABI check. A build that boots
    and joins Wi-Fi but then misbehaves is therefore kept; only one that never
    reaches the network is rolled back.
12. **Wi-Fi power**: TX power is 19.5 dBm from boot, with no PD gating (an
    11 dBm pre-PD cap made the station unreachable on PD-less fixtures);
    measure the ~310 mA TX peaks against the USB budget (S12.5). Modem power
    save is off (`WIFI_PS_NONE`), so the radio idles awake at roughly 70-80 mA.
13. `BUILD_ID` from the current gateware is `0x00000000`; set it at synthesis so
    records identify the image (the firmware also reports the bitstream CRC-32).
