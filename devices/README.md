# Device ledger

One row per StratumZero built, in [`ledger.csv`](ledger.csv). Serial numbers and MAC
addresses are public.

| Column | Meaning |
|---|---|
| `serial` | `SZ-<hardware revision>-<sequence>`, for example `SZ-A-0002`. Assigned at bring-up, never reused. |
| `mac` | The ESP32-S2's factory Wi-Fi station MAC address. It is burned into the chip and is the unit's root identity. The fallback access point is named `StratumZero-` plus the last six digits of the soft-AP MAC, which is this address plus one. |
| `hardware` | Carrier revision. |
| `module` | Compute module (Affogato) revision. |
| `built` | Year and month of bring-up. |
| `firmware_at_last_contact` | The firmware the unit was running when we last saw it. |
| `status` | `bring-up`, `in house`, `sold`, `retired`. |
| `notes` | Rework, known deviations, anything a future support call would need. |

To read a unit's MAC, look at the access-point name, or at your router's client list while
the unit is on your network.

`tools/factory/flash_new_module.sh` flashes a blank module on the programming carrier and
prints its MAC address and access-point name.

`SZ-A-0002` is held for a unit that is still in bring-up (MAC `e8:3d:c1:42:35:ae`); its row
will be added when it is through.

Add a row when a unit is brought up, and update `firmware_at_last_contact` and `status`
when they change. Customer details do not belong here.

## Per-unit timing calibration

Per-unit timing calibration records live in [`calibration/`](calibration/README.md) as
`<serial>.json` and are stored persistently on each unit in ESP32-S2 NVS (`sz_cal`
namespace, survives OTA and USB firmware flashes). Use
[`tools/calibrate_device.py`](../tools/calibrate_device.py) to read, write, or verify a
unit's calibration over HTTP.

## Per-unit OCXO frequency & aging logs

Per-unit OCXO frequency history lives in [`ocxo/`](ocxo/README.md) as append-only
`<serial>.csv` files so long-term aging (`ppb/day`, `ppb/year`) and retrace can be
quantified per unit and per OCXO model. Use
[`tools/record_ocxo.py`](../tools/record_ocxo.py) to capture snapshots from a live unit,
import offline `/api/status` dumps, or compute aging summaries.


