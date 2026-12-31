# Per-Unit OCXO Frequency & Aging Logs

One append-only CSV per unit (`<serial>.csv`, e.g. [`SZ-A-0004.csv`](SZ-A-0004.csv)) tracking the measured free-running frequency of each unit's 10 MHz OCXO (`Y1`) over time so long-term aging, initial offset distribution, and power-cycle retrace can be quantified per unit and per OCXO model.

StratumZero does **not** persist OCXO frequency in NVS and has no analog VCTRL line: firmware disciplines the OCXO digitally on every boot via [`TimeModel`](../../firmware/core/src/timemodel.rs) (rolling 64-second least-squares fit against GNSS PPS). Recording periodic snapshots here lets us track crystal aging across the fleet.

## Reference OCXO Spec (`AOC97FAJC-10.0000`)

From [`libraries/datasheets/AOC97.md`](../../libraries/datasheets/AOC97.md) (Abracon AOC97 series, Rev A):

| Parameter | Spec | Notes |
|---|---|---|
| Initial frequency tolerance | `±1 ppm` (`±1000 ppb`) | At delivery |
| Stability vs. temperature | `±10 ppb` | −40 °C to +95 °C |
| Stability vs. supply / load | `±5 ppb` each | 3.3 V ±5%, ±5% load |
| Aging per day | `±3 ppb` | After 30 days of operation |
| Aging per year | `±500 ppb` | After 30 days of operation |
| Warm-up time | `3 min` | Firmware enforces 180 s `OCXO_WARMING` |

## CSV Schema

Each row summarizes a short capture window of `/api/status` snapshots (`time.model`):

| Column | Units / Format | Meaning |
|---|---|---|
| `recorded_utc` | ISO-8601 UTC | Start timestamp of the capture window |
| `ocxo_part` | string | Installed OCXO part number (e.g. `AOC97FAJC-10.0000`) |
| `firmware` | string | Firmware version running on the unit (e.g. `0.3.0+bffa955`) |
| `uptime_s` | s | Device uptime at first sample |
| `warmup_elapsed_s` | s | Time since OCXO LDO (`U15`) enabled at first sample |
| `soak_state` | enum | `cold_warmup` (< 1 h), `warm_reboot` (reboot while hot), `soaked` (≥ 1 h), `continuous_24h` (≥ 24 h), `unknown` |
| `samples` | count | Number of `/api/status` samples averaged |
| `window_s` | s | Elapsed time between first and last sample |
| `nominal_hz` | Hz | Nominal FPGA tick rate (`10000000`) |
| `est_hz_mean` | Hz | Mean `time.model.est_hz` |
| `freq_offset_ppb_mean` | ppb | Mean `time.model.freq_offset_ppb` (`(est_hz - nominal_hz) / nominal_hz * 1e9`) |
| `freq_offset_ppb_sd` | ppb | Sample standard deviation across the window |
| `freq_offset_ppb_min` | ppb | Minimum `freq_offset_ppb` in the window |
| `freq_offset_ppb_max` | ppb | Maximum `freq_offset_ppb` in the window |
| `freq_sigma_ppb_mean` | ppb | Mean 64 s OLS fit uncertainty (`time.model.freq_sigma_ppb`) |
| `jitter_rms_ns_mean` | ns | Mean PPS capture jitter RMS (`time.model.jitter_rms_ns`) |
| `anchors` | count | Minimum `time.model.anchors` during the window (64 = full window) |
| `phase_inc` | u32 | FPGA `PHASE_INC` register value |
| `gnss_sv_mean` | count | Mean satellites used (`gps.num_sv`) |
| `receiver_tacc_ns` | ns | Mean receiver time accuracy estimate (`time.model.receiver_tacc_ns`) |
| `ambient_c` | °C | Optional ambient temperature if measured |
| `method` | string | `gnss_pps_timemodel` (internal GNSS PPS fit) or `external_counter` |
| `notes` | string | Context (power state, enclosure open/closed, antenna, caveats) |

## Measuring Clean Aging Points

- **Soak before recording aging points:** An OCXO continues settling for tens of minutes to hours after cold power-on, and power-cycling introduces a few ppb of retrace. Tag rows accurately via `soak_state` and use `--soaked-only` when fitting long-term aging rates.
- **Record ambient temperature when available** (`--ambient-c`) and keep the enclosure state consistent.
- **Noise floor:** Over a 64 s GNSS PPS window, `freq_sigma_ppb` is ~0.2 ppb; day-to-day GNSS PPS wander adds ~0.5–1 ppb. Meaningful aging slopes (`ppb/day`, `ppb/year`) require measurements separated by days to weeks.

## Tooling (`tools/record_ocxo.py`)

```bash
# Capture 20 samples (3 s apart) from a live unit and append to devices/ocxo/<serial>.csv
python3 tools/record_ocxo.py capture http://192.168.1.42 --samples 20 --interval 3 --ambient-c 22.0

# Import offline /api/status JSON captures (e.g. captured via fallback AP)
python3 tools/record_ocxo.py import ~/sz-captures/SZ-A-0004-2026-12-30 --serial SZ-A-0004

# Summarize aging per unit and grouped by OCXO model
python3 tools/record_ocxo.py summary
python3 tools/record_ocxo.py summary --soaked-only
```
