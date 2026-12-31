# Changelog

Changes that matter to someone using or updating a StratumZero. The newest release is
first. The section for a version becomes that release's notes on GitHub, so a version
cannot be tagged until it has a section here (see `tools/release/README.md`).

Versions follow [Semantic Versioning](https://semver.org/): the firmware, the `sz-update`
tool and the manual share one version number.

## [0.3.1] - 2026-12-30

### Added

- **Persistent UTC / Local display offset:** configure a default GMT/UTC display offset
  (`UTC-12:00` through `UTC+14:00`, including `:30`/`:45` zones) and toggle between **UTC**
  and **Local** on the OLED (`clock` and `stack` modes) and Web UI header clock via
  `POST /api/display` (`tz_mode`, `utc_offset_min`) or the new **UTC | Local** selector,
  **GMT offset** dropdown, and **Use browser** button in the Web UI.
- **Durable NVS storage (`sz_disp`):** display timezone preference is stored in a dedicated
  ESP32-S2 NVS namespace so it survives reboots, OTA updates, Wi-Fi resets, and calibration
  clears. The 16-bit optical LED bar, NTP server, trigger timestamps, and JSON event logs
  remain strictly UTC/GPS.

### Upgrade notes

- No settings are lost. Saved Wi-Fi networks, per-unit timing calibration, and display
  options carry over across OTA updates.
- The embedded FPGA image is unchanged (ABI 1.2).

## [0.3.0] - 2026-12-25

### Added

- **Per-unit hardware timing calibration:** each unit now stores five calibrated physical
  delays (GNSS antenna cable, LED turn-ON/turn-OFF, trigger-out, trigger-in) durably in
  ESP32-S2 NVS (`sz_cal` namespace, survives OTA and USB app flashes) with `/api/calibration`,
  a web UI calibration card, and `tools/calibrate_device.py`. Uncalibrated units automatically
  use computed stackup defaults.
- **Calibration-aware flashing & OTA provisioning:** added `tools/flash_device.py` (reads
  the unit's ESP32-S2 MAC, resolves `devices/ledger.csv` → `devices/calibration/<serial>.json`,
  and generates/flashes an ESP-IDF NVS v2 calibration partition alongside full or app images)
  and `sz-update --calibration <file.json>` (validates and applies calibration over HTTP
  after an OTA update).
- **Hardware delay alignment (FPGA ABI 1.2):** firmware configures the MAX-M10S
  `CFG-TP-ANT_CABLEDELAY` register, advances the LED timebar via FPGA `ALIGN_PRESET` (`0x14`)
  to cancel digital pipeline lag and LED electro-optical midpoint delay, and compensates
  `J7` trigger output and `J6` trigger input (`FPGA` + `TIM-TM2`) timestamps.
- **Case files in every release**, as `stratumzero-case-vX.Y.Z.zip`: the print-ready
  3D-printed case, the STEP files for a machined aluminium case, and the adapter for the
  25 x 27 mm display.

### Changed

- **Printed case:** the LED light guide is now a separate block that screws in behind the
  front and clamps a sheet of diffuser. The LED and PPS holes are open, so the case
  prints in one material.
- **Display opening** moved 0.85 mm down, so the bottom of the picture is no longer cut
  off on the 25 x 27 mm display.

### Upgrade notes

- No settings are lost. Saved Wi-Fi networks, display options, and any stored per-unit
  calibration carry over across OTA updates.
- Units without stored per-unit calibration automatically apply computed stackup defaults
  on boot until measured values are written via `/api/calibration` or `sz-update --calibration`.
- The embedded FPGA image advances to **ABI 1.2** (`ALIGN_PRESET` at `0x14`); it is loaded
  automatically by the new firmware image.

## [0.2.0] - 2026-12-11

### Changed

- **Power source:** the device now starts on any USB Power Delivery source that offers
  5 V at 1.5 A or more. Before, it required exactly 5 V / 3 A and stayed in
  `POWER_AUTHORIZED` on anything else.
- **Over-current trip:** the switched rails now trip at 1.0 A, down from 2.2 A, so the
  limit sits inside the smallest accepted supply. Measured peak draw at a cold start is
  0.47 A.

### Known gaps

- **No macOS build of `sz-update` in this release.** GitHub's macOS build machines were
  unavailable when it was cut. On a Mac, build the tool yourself (needs
  [Rust](https://rustup.rs)):

  ```sh
  git clone --branch v0.2.0 --depth 1 https://github.com/OrbitalCommons/stratumzero
  cd stratumzero/firmware
  cargo build --release -p sz-update
  ./target/release/sz-update <device address> stratumzero-firmware-v0.2.0.bin
  ```

  The Linux and Windows builds are attached as usual.

### Upgrade notes

- No settings are lost. Saved Wi-Fi networks and display options carry over.
- The FPGA image is unchanged (ABI 1.1).

## [0.1.0] - 2026-12-06

First public release.

### Added

- GNSS-disciplined time on a 16-bit LED word (15.26 µs per step), with trigger input
  timestamps and a trigger output.
- LED word in binary or Gray code.
- OLED clock with rotating status rows, a warm-up countdown, and a `stack` mode that
  repeats the time down the screen.
- Web interface and HTTP API, including live events.
- Up to four saved Wi-Fi networks; the device joins the strongest one in range and
  falls back to its own access point.
- Network updates with automatic rollback, and the `sz-update` tool for macOS, Linux
  and Windows.
- User manual as a versioned PDF.

[0.3.1]: https://github.com/OrbitalCommons/stratumzero/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/OrbitalCommons/stratumzero/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/OrbitalCommons/stratumzero/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/OrbitalCommons/stratumzero/releases/tag/v0.1.0
