# GPS time calibrator

A GNSS-disciplined optical and electrical timing reference. A u-blox MAX-M10S
receiver and a 10 MHz OCXO feed an iCE40UP5K FPGA that timestamps PPS and
trigger edges and shows the fraction of the current UTC second as a 16-bit
binary word on 64 front-panel LEDs, so a camera (or any external device) can
be calibrated against UTC. An ESP32-S2 provides Wi-Fi, a web interface, an
HTTP API (time marks, events, trigger scheduling, calibration sessions) and an
NTP server.

The compute is the **gumstick** ESP32 + iCE40 module, designed in its own
public repository: **[OrbitalCommons/gumstick](https://github.com/OrbitalCommons/gumstick)**
([v1 module, DF40 connectors](https://github.com/OrbitalCommons/gumstick/tree/main/current-df40-connectors),
[v1 interface control document](https://github.com/OrbitalCommons/gumstick/blob/main/current-df40-connectors/docs/ICD-v1.md),
[programming carrier](https://github.com/OrbitalCommons/gumstick/tree/main/programming-carrier)).
It is included here as a git submodule at `third_party/gumstick`
(`git submodule update --init`) for the scripts that cross-check the carrier
against the module.

## Repository map

| Path | Contents |
|---|---|
| [`boards/gps-time-calibrator/`](boards/gps-time-calibrator/README.md) | Carrier board, KiCad 10 (2-layer, 180 × 100 mm). Schematic, PCB, libraries, fab outputs ([status](boards/gps-time-calibrator/fab/STATUS.md)), design reviews, test points, [bring-up/integration guide](boards/gps-time-calibrator/docs/integration/README.md). |
| [`boards/gps-time-calibrator/case/`](boards/gps-time-calibrator/case/README.md) | Two-colour 3D-printed case (yapCAD DSL source, STL/3MF exports). |
| [`docs/fpga-spi-abi.md`](docs/fpga-spi-abi.md) | The FPGA ↔ ESP32 SPI register ABI shared by firmware and gateware. |
| [`firmware/`](firmware/README.md) | Rust firmware for the ESP32-S2: bring-up state machine, FPGA loader, GNSS (UBX) handling, web UI, HTTP API, NTP server, emulator support. |
| [`gateware/`](gateware/README.md) | Verilog for the iCE40UP5K: 64-bit timebase, PPS/trigger capture FIFO, optical word display, trigger-out scheduler, SPI slave. |
| [`validation/`](validation/README.md) | Test, validation and webcam calibration plan; master clock selection; bring-up adapter boards. |
| `tools/hardware/` | Python (KiCad `pcbnew`) scripts that generated and audit the board. |
| [`libraries/datasheets/`](libraries/datasheets/README.md) | Datasheets cited by the design. |
| [`docs/pcb-playbook/`](docs/pcb-playbook/README.md) | Layout preferences, review checklist and the kicadmium quality profile. |
| `third_party/gumstick/` | Submodule: the ESP32 + iCE40 module designs. |

## Working on the board (kicadmium)

The board is set up for the
[kicadmium](https://github.com/meawoppl/agent-portal-plugins/tree/main/kicadmium)
Agent Portal plugin: [`.kicad-pcb.json`](.kicad-pcb.json) declares the
`gps-time-calibrator` project and [`AGENTS.md`](AGENTS.md) has the setup.

```sh
git submodule update --init
agent-portal plugin open kicadmium        # add ?project=gps-time-calibrator
kicadmium kct -- lint run boards/gps-time-calibrator/calibrator.kicad_pcb --format json > /tmp/lint.json
python3 tools/hardware/calibrator_export.py --published   # fab policy after a workbench publish
```

## History

Split out of [meawoppl/bp-test](https://github.com/meawoppl/bp-test) with
history preserved for the calibrator paths (including the 24 unpushed commits
of the `gps-calibrator-drc-fixes` branch, which this repo now carries).
Tag `gps-calibrator-rfc-v1` marks the earlier RFC snapshot.
