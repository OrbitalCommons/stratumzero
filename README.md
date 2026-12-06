# StratumZero

**The clock your camera can't argue with.** StratumZero is a GNSS-disciplined
reference clock you can point a camera at: the most precise *visual* clock we
know how to build. In NTP terms, stratum 0 is the reference clock everything
else is measured against; StratumZero is that reference, made visible.

It is a GNSS-disciplined optical and electrical timing reference. A u-blox MAX-M10S
receiver and a 10 MHz OCXO feed an iCE40UP5K FPGA that timestamps PPS and
trigger edges and shows the fraction of the current UTC second as a 16-bit
binary word on 64 front-panel LEDs, so a camera (or any external device) can
be calibrated against UTC. An ESP32-S2 provides Wi-Fi, a web interface, an
HTTP API (time marks, events, trigger scheduling, calibration sessions) and an
NTP server.

The compute is the **Affogato** ESP32 + iCE40 module, designed in its own
public repository: **[OrbitalCommons/affogato](https://github.com/OrbitalCommons/affogato)**
([v1 module, DF40 connectors](https://github.com/OrbitalCommons/affogato/tree/main/current-df40-connectors),
[v1 interface control document](https://github.com/OrbitalCommons/affogato/blob/main/current-df40-connectors/docs/ICD-v1.md),
[programming carrier](https://github.com/OrbitalCommons/affogato/tree/main/programming-carrier)).
It is included here as a git submodule at `third_party/affogato`
(`git submodule update --init`) for the scripts that cross-check the carrier
against the module. The module shares its name with
[meawoppl/affogato](https://github.com/meawoppl/affogato), the iCE40 + ESP32 build and
flash tool covered in `boards/stratumzero/docs/integration/affogato.md`.

## Repository map

| Path | Contents |
|---|---|
| [`boards/stratumzero/`](boards/stratumzero/README.md) | StratumZero carrier board (KiCad files keep the historical `calibrator.*` names), KiCad 10 (2-layer, 180 × 100 mm). Schematic, PCB, libraries, fab outputs ([status](boards/stratumzero/fab/STATUS.md)), design reviews, test points, [bring-up/integration guide](boards/stratumzero/docs/integration/README.md). |
| [`boards/stratumzero/case/`](boards/stratumzero/case/README.md) | Two-colour 3D-printed case (yapCAD DSL source, STL/3MF exports). |
| [`devices/`](devices/README.md) | Ledger of units built: serial number, MAC address, hardware revision, status. |
| [`docs/manual.md`](docs/manual.md) | **User manual**: setup, synchronising cameras and triggered equipment, retrieving GNSS-referenced data, faults, API quick reference. Published as a PDF with every release (`tools/docs/`). |
| [`docs/fpga-spi-abi.md`](docs/fpga-spi-abi.md) | The FPGA ↔ ESP32 SPI register ABI shared by firmware and gateware. |
| [`firmware/updater/`](firmware/updater/README.md) | `sz-update`, the network update tool shipped with each release. |
| [`firmware/`](firmware/README.md) | Rust firmware for the ESP32-S2: bring-up state machine, FPGA loader, GNSS (UBX) handling, web UI, HTTP API, NTP server, emulator support. |
| [`gateware/`](gateware/README.md) | Verilog for the iCE40UP5K: 64-bit timebase, PPS/trigger capture FIFO, optical word display, trigger-out scheduler, SPI slave. |
| [`validation/`](validation/README.md) | Test, validation and webcam calibration plan; master clock selection; bring-up adapter boards. |
| `tools/hardware/` | Python (KiCad `pcbnew`) scripts that generated and audit the board. |
| [`libraries/datasheets/`](libraries/datasheets/README.md) | Datasheets cited by the design. |
| [`docs/pcb-playbook/`](docs/pcb-playbook/README.md) | Layout preferences, review checklist and the kicadmium quality profile. |
| `third_party/affogato/` | Submodule: the ESP32 + iCE40 module designs. |

## Working on the board (kicadmium)

The board is set up for the
[kicadmium](https://github.com/meawoppl/agent-portal-plugins/tree/main/kicadmium)
Agent Portal plugin: [`.kicad-pcb.json`](.kicad-pcb.json) declares the
`stratumzero` project and [`AGENTS.md`](AGENTS.md) has the setup.

```sh
git submodule update --init
agent-portal plugin open kicadmium        # add ?project=stratumzero
kicadmium kct -- lint run boards/stratumzero/calibrator.kicad_pcb --format json > /tmp/lint.json
python3 tools/hardware/calibrator_export.py --published   # fab policy after a workbench publish
```

## History

Split out of [meawoppl/bp-test](https://github.com/meawoppl/bp-test) with
history preserved for the calibrator paths (including the 24 unpushed commits
of the `gps-calibrator-drc-fixes` branch, which this repo now carries).
Tag `gps-calibrator-rfc-v1` marks the earlier RFC snapshot. The project was
renamed from "GPS time calibrator" to StratumZero on 2026-10-20 (GitHub
redirects `OrbitalCommons/gps-time-calibrator`). Internal identifiers kept on
purpose: KiCad file names (`calibrator.kicad_*`), `tools/hardware/calibrator_*.py`,
fab output names, the FPGA ABI `ID` value `0x4743414C` ("GCAL"), and the
silkscreen on the already-ordered beta boards.

## Open issues for beta bring-up and the next revision

- **Timebase is 10 MHz, not 80 MHz.** The iCE40UP5K's only PLL outputs through
  ball 35's IO cell, which is the GPS PPS input, so the ×8 PLL cannot be
  placed. Ticks are 100 ns; firmware reads `TICK_HZ`. Next revision: move PPS
  to ball 37, 43 or 45 (`gateware/ABI-NOTES.md`).
- **ESP32-S2 RAM is tight.** After trimming buffers, an HTTP worker pool and
  steady-state code that never allocates, the beta board keeps 33–37 KB of heap
  free with the web UI open (low-water mark ~8 KB). The HTTP server has 2 workers
  and a 2-deep queue; a third worker exhausted the heap. Watch `GET /api/system`
  when adding endpoints (`firmware/README.md`).
- **OCXO edges interfere with Wi-Fi.** The 10 MHz clock's harmonics reach the
  2.4 GHz antenna. Antenna choice and placement recovered most of the loss
  (91 % of pings with the OCXO on); next revision: filter and shield the clock
  line (`validation/ocxo-wifi/`, issue #6).
- **Back-power paths** at boot (GPIO43 into the unpowered GPS RXD, LED_OE_N
  pull-up into +3V3_LOGIC): scope at cold boot (`boards/stratumzero/fab/STATUS.md`).
- **Holdover display**: the display blanks without PPS; holdover phase
  correction via `PHASE_ADJ` is not implemented yet.

## License

[MIT](LICENSE). Third-party datasheets and vendor 3D models included for
reference keep their own terms; see `NOTICE`.
