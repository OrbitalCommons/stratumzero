# Emulation research and results (2026-10-20)

## What Espressif ships

| Emulator | Version installed | Install location | ESP32-S2 | Notes |
|---|---|---|---|---|
| **esp-emu** (`espressif/esp-emulator`), Espressif's full-system emulator written in Rust | 0.50.0 (Linux arm64 prebuilt via the project's `install.sh`) | `~/.local/bin/esp-emu` | **No** | Chips: ESP32-C3, C5, C6, H2, P4, S3, S31. Wi-Fi soft AP (WPA2/WPA3, DHCP), BLE, Thread, OpenETH/GMAC, slirp user networking with `hostfwd` (TCP and UDP), TAP, UART0 + UART1 TCP side channel, USB-Serial-JTAG, GPIO, I2C register-file devices (`--i2c-dev`), SPI flash, RMT, LEDC, PCNT, MCPWM, timers, watchdogs, crypto, GDB stub, Perfetto traces. Takes a merged flash image. |
| Espressif QEMU fork (`espressif/qemu`) | esp-develop-9.2.2-20260417, `qemu-xtensa-softmmu` aarch64-linux-gnu | `~/.local/opt/esp-qemu/qemu/bin/qemu-system-xtensa` | **No** | `-machine help` lists only `esp32` and `esp32s3` (plus generic Xtensa boards). OpenETH networking, no Wi-Fi. |

Some web summaries list ESP32-S2 for QEMU; the installed binary does not
provide such a machine, and esp-emu's `--chip` rejects `esp32s2`. Neither tool
can run an ESP32-S2 image today.

Sources: https://github.com/espressif/esp-emulator ,
https://github.com/espressif/qemu/releases ,
https://developer.espressif.com/blog/2026/09/zephyr-espressif-qemu-hello-world/ .

## Substitute used

The closest supported sibling is the **ESP32-S3** (Xtensa LX7 like the S2,
same ESP-IDF v5.5.5, same `esp-idf-svc`/lwIP/Wi-Fi APIs). The device crate is
built unchanged for `xtensa-esp32s3-espidf` with `--features sim`:

- `sim` replaces only the HAL (`device/src/board.rs`) with
  `stratumzero_core::sim::SimBoard`: a register-level model of the gateware (it decodes
  the exact SPI ABI byte stream, models the FIFO, watchdog, trigger scheduler,
  10 MHz timebase, 2-tick input capture latency and timebase reset on clock
  loss), a UBX-level MAX-M10S (MON-VER, VALSET/ACK/NAK, VALGET, baud changes,
  RAM config lost on power-off, NAV-PVT/NAV-TIMEGPS/TIM-TP/TIM-TM2 with
  last-edge-per-epoch decimation, NMEA before configuration), the HUSB238, the
  eFuse current mirror, the OLED/DAC bus and an optional J7→J6 loopback.
- Everything above the HAL is the S2 code: power sequencer, configuration
  transaction, time model, joins, sessions, API, HTTP/SSE server, NTP server,
  Wi-Fi STA, NVS.
- `sdkconfig.defaults.esp32s3` only moves the console to UART0 (the S2 build
  uses USB CDC because UART0's pins are the GPS link).

Not exercised in emulation: the S2-specific HAL (`board.rs`: GPIO/ISR, FSPI
DMA, I2C master driver, ADC calibration, UART1 on GPIO43/44, iCE40 loader on real
pins) — it is cross-compiled for the S2 but only hardware can test it. The
loader sequence itself is unit-tested against a mock port in `core/src/ice40.rs`.

## Results

`scripts/emu_smoke.sh`:

1. boots `build/stratumzero-emu-esp32s3-merged.bin` (bootloader + `partitions_4mb.csv` + app),
2. the firmware joins the emulator's soft AP `myssid` (WPA3-SAE negotiated), gets
   192.168.4.2 by DHCP,
3. host `127.0.0.1:18080` → device `:80` and `127.0.0.1:12300/udp` → device `:123`,
4. `scripts/smoke_test.py` waits for RUN and checks the UI, `/api/status`,
   `/api/time`, `/api/gps`, `/api/timemarks` (cursor + long-poll), SSE,
   `/api/events`, `POST /api/trigger/out` (pulse reported at the scheduled time,
   ±10 ns in the model; late request → 422), `/api/display`, a calibration
   session with a periodic output looped back into the input, and an NTP query
   (mode 4, origin echo, stratum 1, refid GPS).

All checks passed. The NTP offset against the host is large by design in the
emulator (the simulated GPS epoch is the build time; there is no wall clock in
the emulated board). The host simulator (`scripts/host_smoke.sh`), which seeds
the simulated GPS from the host clock, verifies the absolute values: device UTC
within 1 ms of the host clock and NTP offset ≈ 0.07 ms.

Ideas not yet used: `--uart1-tcp` could stream recorded UBX captures from a real
receiver into UART1, and `--i2c-dev 0:0x08,reg=0x00=0x1A,reg=0x01=0x4C` can stand
in for the HUSB238, which would let a "half-sim" build exercise the real UART/I2C
drivers in the emulator (on S3 pin numbers).
