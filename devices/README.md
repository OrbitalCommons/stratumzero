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
