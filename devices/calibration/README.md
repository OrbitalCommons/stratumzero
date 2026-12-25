# Per-Unit Hardware Timing Calibration

Each StratumZero unit has a small, durable calibration record stored both:
- **On the device** in ESP32-S2 NVS (`nvs` partition, namespace `"sz_cal"`, key `"cal_v1"`, CRC32-protected 156-byte binary blob). It survives OTA updates, USB application flashes, and Wi-Fi resets (`POST /api/wifi {"clear":true}` only touches the `"stratumzero"` namespace).
- **In this directory** as `<serial>.json` (e.g. [`SZ-A-0001.json`](SZ-A-0001.json)).

When no calibration blob is present in NVS (such as an already-shipped unit upgraded via OTA), firmware automatically uses the computed stackup defaults (`source: "computed_default"`).

## Fields and Sign Conventions

All five delay parameters are integers in **nanoseconds**:

| Field | Default (ns) | Valid Range | Meaning & Where Applied |
|---|---:|---|---|
| `ant_cable_delay_ns` | `35` | `-10000..=10000` | GNSS antenna LNA + coax + PCB CPW feed delay. Written to MAX-M10S `CFG-TP-ANT_CABLEDELAY` (`0x3005_0001`, I2) in RAM and verified via `UBX-CFG-VALGET`. Positive values advance `TIMEPULSE` and `UBX-TIM-TM2` to cancel RF feed lag. |
| `led_ton_ns` | `87` | `-5000..=13000` | Photodetector-measured delay from the FPGA `led_bits` clock edge to the 50% optical turn-ON edge of the LED bar. |
| `led_toff_ns` | `182` | `-5000..=13000` | Photodetector-measured delay from the FPGA `led_bits` clock edge to the 50% optical turn-OFF edge of the LED bar. |
| `trig_out_delay_ns` | `20` | `-10000..=10000` | Electrical `J7` trigger-output propagation delay after the FPGA `TRIG_OUT_AT` edge (excluding the 1.5-tick `INPUT_CAPTURE_LATENCY_TICKS` already modeled in firmware). Subtracted when scheduling `TRIG_OUT_AT` and added back when reporting `EventKind::TrigOut` timestamps. |
| `trig_in_delay_ns` | `705` | `-10000..=50000` | Electrical `J6` trigger-input analog front-end delay relative to PPS capture (`R8/R9/C75` RC + `U9` TLV3501 + `U7` LVC1G17 minus PPS PCB trace). Subtracted from both FPGA `TrigRise`/`TrigFall` timestamps and MAX-M10S `UBX-TIM-TM2` rising/falling timestamps so both are referenced to the `J6` SMA connector. |

### Optical Display Alignment (`ALIGN_PRESET`, FPGA ABI 1.2)

The FPGA reloads the lower 32 bits of its 48-bit display phase accumulator from `ALIGN_PRESET` (`0x14`) on every aligned PPS:

```text
digital_ns       = 1.5 + 5.0 * (1e9 / tick_hz)          # 501.5 ns at 10 MHz
led_mid_ns       = (led_ton_ns + led_toff_ns) / 2       # 134.5 ns default
advance_ns       = digital_ns + led_mid_ns              # 636.0 ns default
ALIGN_PRESET     = round(advance_ns * 1e-9 * 2^48)      # 179_018_085 (0x0AAB_88A5)
```

Advancing by the ON/OFF midpoint centers the optical bit transitions symmetrically around the true GPS/UTC epoch (default residual: `±47.5 ns` on turn-ON/turn-OFF).

## Bench Measurement Procedure (Per-Unit Bring-Up)

Use [`tools/calibrate_device.py`](../../tools/calibrate_device.py) to push and verify per-unit measurements over HTTP (`GET`/`POST`/`DELETE /api/calibration`).

1. **Zero electro-optical and trigger offsets temporarily** (keeping your antenna cable delay if known):
   ```bash
   python3 tools/calibrate_device.py apply http://<device> \
     --serial SZ-A-0003 \
     --ant-cable 35 --led-ton 0 --led-toff 0 --trig-out 0 --trig-in 0
   ```
   With `led_ton_ns=0, led_toff_ns=0`, the FPGA's `ALIGN_PRESET` automatically cancels the `501.5 ns` digital pipeline (`PPS_PCB + 5 ticks`), so the LED bar's digital clock edge sits right at the GPS `TIMEPULSE` epoch!

2. **Measure `led_ton_ns` and `led_toff_ns` (photodiode vs GPS PPS):**
   - Probe GPS `TIMEPULSE` (or `TP_PPS`) on Ch1 and a fast photodiode viewing the LSB / MSB LED at nominal brightness (`50%`, `LED_VDD ≈ 3.8 V`) on Ch2.
   - Because `ALIGN_PRESET` has already cancelled the 501.5 ns digital lag, the measured delay from GPS PPS rising edge to the 50% optical turn-ON edge is directly `led_ton_ns`, and to the 50% optical turn-OFF edge (on a `1 -> 0` transition aligned to PPS, e.g. bit 15 turning off at PPS rollover) is directly `led_toff_ns`.

3. **Measure `trig_out_delay_ns` (J7 vs GPS PPS):**
   - Schedule a 1 Hz `trig_out` pulse on the whole second (`POST /api/trigger/out {"at":"next","width_us":100,"period_us":1000000}`).
   - Measure `t(J7_rise) - t(GPS_PPS_rise)` on the oscilloscope (with `trig_out_delay_ns=0`). Average over ≥10 pulses to average out the ±50 ns 10 MHz clock quantization: the mean delta is `trig_out_delay_ns`.

4. **Measure `trig_in_delay_ns` (J7 → J6 coax loopback):**
   - First apply the measured `trig_out_delay_ns` (keeping `trig_in_delay_ns=0`).
   - Connect `J7` (`TRIG_OUT`) to `J6` (`TRIG_IN`) with a short coax cable of known propagation delay `t_coax_ns` (e.g. `1.5 ns` for 30 cm RG-316).
   - Fire several `trig_out` pulses and inspect `/api/events`: the average `t(trig_rise) - t(trig_out) - t_coax_ns` is `trig_in_delay_ns`. (Equivalently, `TIM-TM2` rising time minus `trig_out` time minus `t_coax_ns` gives the same value.)

5. **Measure/enter `ant_cable_delay_ns`:**
   - Either measure coax length (`length_m * 5.0 ns/m` for RG-174/RG-316 + active puck LNA group delay, typically ~15–20 ns → ~35 ns total for a 3 m active puck) or zero against a known reference GNSS 1PPS receiver.

6. **Write final calibration to device NVS and save to repo:**
   ```bash
   python3 tools/calibrate_device.py apply http://<device> \
     --serial SZ-A-0003 \
     --ant-cable 35 --led-ton 89 --led-toff 178 --trig-out 19 --trig-in 698 \
     --notes "bench cal: 3m puck, PD300 photodiode, 30cm RG316 loopback" \
     --save devices/calibration/SZ-A-0003.json
   ```
   Or load an existing JSON file onto a device:
   ```bash
   python3 tools/calibrate_device.py apply http://<device> --file devices/calibration/SZ-A-0003.json
   ```

## Provisioning During Firmware Flashes

Two tools can provision per-unit calibration alongside firmware flashing:

### 1. USB Factory Flash (`tools/flash_device.py`)

[`tools/flash_device.py`](../../tools/flash_device.py) generates a verified 16 KiB (`0x4000`) ESP-IDF NVS v2 partition containing namespace `"sz_cal"` / key `"cal_v1"` (exact 156-byte `SZC1` + CRC32 blob) using only the Python standard library, and flashes via `esptool` (default, matching the ESP32-S2 USB-OTG ROM notes in `firmware/README.md`) or `espflash`.

If neither `--serial` nor `--calibration` is passed, it queries the attached ESP32-S2's MAC address and resolves the unit in `devices/ledger.csv` → `devices/calibration/<serial>.json`:

```bash
# Full factory flash: auto-detect MAC -> patch NVS at 0x9000 -> flash at 0x0
python3 tools/flash_device.py -p /dev/cu.usbmodem* \
  --full-flash firmware/build/stratumzero-esp32s2-merged.bin

# App-only USB flash (leaves existing NVS calibration untouched)
python3 tools/flash_device.py -p /dev/cu.usbmodem* \
  --app firmware/build/stratumzero-esp32s2-app.bin

# Write ONLY the calibration NVS partition at 0x9000
python3 tools/flash_device.py -p /dev/cu.usbmodem* --serial SZ-A-0001 --nvs-only

# Offline: emit the standalone 16 KiB NVS binary without touching hardware
python3 tools/flash_device.py --serial SZ-A-0001 --emit-nvs /tmp/SZ-A-0001-nvs.bin
```

### 2. Network OTA + Calibration (`sz-update --calibration`)

`sz-update` validates the calibration JSON up-front before uploading firmware, then posts it to `/api/calibration` and verifies NVS persistence once the device restarts on the new slot:

```bash
sz-update 192.168.1.42 stratumzero-firmware-v0.3.0.bin \
  --calibration devices/calibration/SZ-A-0003.json

# Or apply calibration over the network without reflashing firmware:
sz-update 192.168.1.42 --calibration devices/calibration/SZ-A-0003.json
```
