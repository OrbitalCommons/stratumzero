# StratumZero user manual

For the revision A carrier with the Affogato compute module, running the beta firmware
(`firmware/`, December 2026). It covers setting the device up, synchronising external
equipment to it, and retrieving the GNSS-referenced data it produces.

`DEV` in the examples is the device's address, for example `192.168.1.159`. The examples
use `curl` and `jq`. Example responses were captured from the host simulator
(`firmware/scripts/run_host_sim.sh`), which runs the same firmware logic against a
simulated board; values on real hardware differ, the shapes do not.

**Contents**

1. [What it does](#1-what-it-does)
2. [Connections and controls](#2-connections-and-controls)
3. [First power-up](#3-first-power-up)
4. [Network setup](#4-network-setup)
5. [Reading the device](#5-reading-the-device)
6. [Synchronising external equipment](#6-synchronising-external-equipment)
7. [Retrieving GNSS-referenced outputs](#7-retrieving-gnss-referenced-outputs)
8. [Accuracy and limits](#8-accuracy-and-limits)
9. [Faults and troubleshooting](#9-faults-and-troubleshooting)
10. [Maintenance](#10-maintenance)
11. [API quick reference](#11-api-quick-reference)

---

## 1. What it does

StratumZero is a GNSS-disciplined time reference with an optical output. A u-blox
MAX-M10S receiver supplies UTC and one pulse per second (PPS). A 10 MHz oven-controlled
oscillator (OCXO) is counted by an FPGA in 100 ns ticks, and the firmware fits those
ticks to the PPS so that any tick can be placed on the UTC timeline. From that one
timebase the device provides:

| Output | What it is | Section |
|---|---|---|
| **Optical time word** | 64 LEDs showing the fraction of the current UTC second as a 16-bit binary number, four identical rows. One step is 1/65536 s (15.26 µs). | [6.1](#61-cameras-the-optical-time-word) |
| **Trigger input** (SMA) | Any 0–5 V edge is timestamped in hardware on the 100 ns tick, and independently by the GNSS receiver. | [6.2](#62-timestamping-an-external-signal-trigger-in) |
| **Trigger output** (SMA) | A 5 V pulse, or a pulse train, that starts on an exact tick at a UTC time you choose. | [6.3](#63-firing-external-equipment-at-a-utc-time-trigger-out) |
| **NTP server** | Stratum 1 over Wi-Fi, for coarse (millisecond) host clock setting. | [6.5](#65-setting-a-computers-clock-ntp) |
| **HTTP API and web page** | Time, position, receiver messages, every timestamped event, and all settings. | [7](#7-retrieving-gnss-referenced-outputs) |

The FPGA is the only part that touches a timing edge. USB, Wi-Fi, the web server and the
displays never decide when something happened.

## 2. Connections and controls

All connectors are on the right-hand edge, top to bottom:

| Connector | Use | Electrical |
|---|---|---|
| **USB-C** (J3) | Power, and USB data to the ESP32-S2. | Needs a USB Power Delivery source that offers **5 V at 1.5 A or more**. The device never requests more than 5 V. It will not turn on its loads from a source that offers less current. |
| **INPUT** (J6, SMA) | Trigger input. | 0–5 V logic, threshold 2.5 V. An RC filter (about 0.7 µs, cut-off ~160 kHz) rejects very short pulses. Not a protected industrial input: stay within 0–5 V. |
| **OUTPUT** (J7, SMA) | Trigger output. | 5 V logic for a **high-impedance** load. It will not drive 5 V into 50 Ω. |
| **GPS ANT** (J5, SMA) | Active GNSS antenna. | Supplies antenna bias (3.3 V, 50 mA maximum). Give the antenna a clear view of the sky. |

On the board:

- **Wi-Fi antenna**: a U.FL lead on the compute module. Keep the antenna and its cable
  away from the oscillator end of the board (see [9](#9-faults-and-troubleshooting)).
- **Backup cell** (BT1): fit an **ML1220** rechargeable cell, + side up. It keeps the
  receiver's clock and satellite data for about three weeks unpowered, so restarts get a
  fix quickly. Do not fit a CR1220: the circuit would try to charge it.
- **OLED**: time and status for people ([5.1](#51-the-oled)).
- **PPS LED** (beside the GPS ANT connector): blinks once a second when the receiver has
  time.
- **SJ1** solder jumper: bridged, it ties the LED supply to 5 V for fixed full
  brightness. Leave it open to keep brightness adjustable.

There are no buttons. Everything is set over the network.

## 3. First power-up

1. Connect the GNSS antenna and the Wi-Fi antenna.
2. Plug in USB-C power.
3. Watch the OLED. The device brings its rails up in order and shows
   `WARMING UP  ETA m:ss` while the oscillator's oven stabilises. The warm-up is a fixed
   **3 minutes**; with a sky view, the receiver usually has time before it ends.
4. When the big clock shows `hh:mm:ss` and the LED array lights, the device is in **RUN**
   and its outputs are calibrated.

The firmware state is shown on the OLED and in `GET /api/status`:

| State | Meaning |
|---|---|
| `WAIT_POWER`, `POWER_AUTHORIZED` | Checking the USB-C source. Stays here if the source does not offer 5 V at 1.5 A or more. |
| `LOAD_ON`, `GPS_ON` | Switched 5 V on, receiver powered and configured. |
| `OCXO_WARMING` | Oscillator on; 3-minute warm-up. |
| `TIME_ACQUIRE` | Waiting for 10 good PPS intervals, a confirmed second, and the leap-second count. |
| `RUN` | Time valid. The LED word and the trigger output are enabled. |
| `FAULT` | A named fault; loads are off ([9](#9-faults-and-troubleshooting)). |

Outside RUN the LED array is blank: the device never shows a time word it cannot stand
behind. If GNSS is lost in RUN, it drops to `TIME_ACQUIRE` and blanks until it requalifies.

## 4. Network setup

The device remembers up to **four** Wi-Fi networks. Each time it connects, it scans and
joins the strongest saved network in range.

**With no usable network** (new device, new site, or after a wipe) it starts its own
access point:

- Network name `StratumZero-XXXXXX` (the last six digits of its address), password
  `stratumzero`.
- Join it and open `http://192.168.71.1/`.
- Add your network:

```bash
curl -s -XPOST http://192.168.71.1/api/wifi -d '{"ssid":"MyNetwork","password":"MyPassword"}'
```

The device reboots, joins the network, and shows its address on the OLED's rotating
status rows (`IP 192.168.x.y`). While in access-point mode it retries its saved networks
every 60 seconds.

**Managing saved networks** (from any network the device is on):

```bash
curl -s http://DEV/api/wifi                                        # list saved networks and the current address
curl -s -XPOST http://DEV/api/wifi -d '{"ssid":"Lab","password":"..."}'   # add, or update a password
curl -s -XPOST http://DEV/api/wifi -d '{"remove":"Lab"}'           # forget one
curl -s -XPOST http://DEV/api/wifi -d '{"clear":true}'             # forget all (falls back to the access point)
```

Adding a network while the device is already connected does not reboot it. Passwords are
never returned by the API.

The web server handles two requests at a time and queues two more. One open copy of the
web page is fine; several pages or a script polling hard will see `503 busy`.

## 5. Reading the device

### 5.1 The OLED

The OLED is for people. It is not a calibrated output; use the LED word or the trigger
ports for measurements. It redraws once a second, timed to change on the UTC second.

| Mode | Shows |
|---|---|
| `clock` (default) | `hh:mm:ss` UTC in large digits. Two rows below rotate every 3 s through: date and uncertainty, state, GNSS fix and satellites, last trigger, power, and the network address. |
| `stack` | `hh:mm:ss` in small text sixteen times: two per row on all eight rows. Useful when a camera should see the time at several heights in the frame. |

```bash
curl -s -XPOST http://DEV/api/display -d '{"oled_mode":"stack"}'
curl -s -XPOST http://DEV/api/display -d '{"oled":false}'           # blank the OLED during optical measurements
```

The mode is also in the web page's Display section. It is not saved: the device boots in
`clock`.

**Every screen the OLED can show.** These are drawn by the firmware's own display code
(`firmware/host-sim/src/bin/oled_gallery.rs`), so they match the panel pixel for pixel.

| Screen | When you see it |
|---|---|
| ![Warm-up screen: dashes and WARMING UP ETA 1:58](img/manual/oled/warmup-1.png) | **Start-up.** Dashes in place of the time. `WARMING UP  ETA m:ss` counts down the 3-minute oscillator warm-up; the ETA disappears while the device then waits for GNSS time. The bottom row rotates through the status lines below. |
| ![Clock with date and uncertainty](img/manual/oled/clock-1.png) | **Clock, page 1.** The date, then the lock state and time uncertainty. `UTC` means locked and in RUN; `ACQUIRING` and `HOLDOVER` appear in those states. |
| ![Clock with state and GNSS](img/manual/oled/clock-2.png) | **Clock, page 2.** The firmware state, then the GNSS fix (`3D`), satellites in use (`9sv`), and `OCXO` when the 10 MHz clock is present (`----` when not). |
| ![Clock with last trigger and power](img/manual/oled/clock-3.png) | **Clock, page 3.** The last trigger-input edge: its count and its time within the second (`IN --` if none yet). Then the USB-C contract and the switched load current. |
| ![Clock with network address](img/manual/oled/clock-4.png) | **Clock, page 4.** The network line: `IP a.b.c.d` when joined, `AP StratumZero-XXXXXX 192.168.71.1` in access-point mode, `STA <name> connecting` while joining. Pages change every 3 seconds. |
| ![Stack mode: the time sixteen times](img/manual/oled/stack.png) | **Stack mode.** `hh:mm:ss` sixteen times. |
| ![Stack mode before time is valid](img/manual/oled/stack-no-time.png) | **Stack mode, no valid time** (start-up, or GNSS lost). |
| ![Fault in clock mode](img/manual/oled/clock-fault.png) | **Fault, clock mode.** The fault name in inverse video replaces the first status row and stays until the fault clears. See [9](#9-faults-and-troubleshooting). |
| ![Fault in stack mode](img/manual/oled/stack-fault.png) | **Fault, stack mode.** The fault takes the bottom row. |

### 5.2 The LED word

Four identical rows of sixteen LEDs. Bit 15 is on the left, bit 0 on the right. The word
is `floor(65536 × fraction of the UTC second)`:

| Bit | Changes every | Bit | Changes every |
|---|---|---|---|
| 15 | 500 ms | 7 | 1.953 ms |
| 14 | 250 ms | 6 | 976.6 µs |
| 13 | 125 ms | 5 | 488.3 µs |
| 12 | 62.5 ms | 4 | 244.1 µs |
| 11 | 31.25 ms | 3 | 122.1 µs |
| 10 | 15.63 ms | 2 | 61.04 µs |
| 9 | 7.813 ms | 1 | 30.52 µs |
| 8 | 3.906 ms | 0 | 15.26 µs |

At the top of each second all 64 LEDs go dark together (`0xFFFF → 0x0000`).

**Binary or Gray code.** The word can be shown two ways (`code` in the display settings):

| Code | What the LEDs show | Choose it when |
|---|---|---|
| `binary` (default) | The count itself. Several LEDs often change together; at `0x7FFF → 0x8000` all sixteen do. | You want to read the word directly, or use the all-dark instant at the top of the second as a landmark. |
| `gray` | The reflected Gray code of the count, `w ^ (w >> 1)`. **One LED changes per step.** | A frame may straddle a change (long exposures, rolling shutters) and you want a decode that is never off by more than one step. |

In Gray code each LED changes half as often for the same 15.26 µs resolution, and only
four LEDs (one column) switch at a time instead of up to 64. To get the count back:

```python
def from_gray(g):          # g: the 16 LEDs read as a number, bit 15 on the left
    b = g
    while g := g >> 1:
        b ^= g
    return b
```

At the top of the second the word is re-zeroed on the GNSS pulse. In Gray code that is a
single-LED change when the count has reached `0xFFFF`, and can be two or three LEDs when
the pulse arrives a step early. Test patterns are never Gray-coded.

Display settings (`POST /api/display`, or the web page):

- `code`: `binary` or `gray` (above).
- `mode`: `time` (the calibrated word; lit only in RUN), `pattern` (a fixed word),
  `walk` (one bit walking), `blank`. Patterns are labelled `UNCALIBRATED TEST PATTERN`.
- `brightness_pct` (0–100), or `led_vdd` (2.89–4.67 V), or `dac_code` (0–4095, 0 is
  brightest). Brightness is set by the LED supply voltage, so it is not linear in light.
  Set it once per measurement run and record it.
- `pps_align`: re-zero the word on every PPS (default on).

### 5.3 The web page

`http://DEV/` is the control panel. It refreshes once a second.

![The web page: status header and panels](img/manual/web-overview.png)

The header shows the state (green `RUN`), UTC, the time uncertainty, the firmware version,
uptime and network address. The read-only panels are:

| Panel | Shows |
|---|---|
| GNSS receiver | Fix type and satellites, whether the receiver's time is valid, its firmware, and message counters. |
| PPS / OCXO discipline | Lock state, the oscillator's measured frequency and offset in ppb, PPS jitter, and PPS counts. |
| Power | The USB-C contract, the switched load current, which rails are on, and warm-up time elapsed. |
| FPGA | Whether it is loaded, its tick rate, clock and PPS status, and event counts. |

The **Power** panel's buttons: **Clear fault** resets a latched fault, **Shutdown loads**
turns the GNSS, oscillator and display rails off in order, and **Start** brings them back.

**Optical display panel**

![Optical display panel](img/manual/web-display.png)

The row of dots is a live copy of the LED word, with its hex value and the LED supply
voltage underneath.

| Control | Options | Effect |
|---|---|---|
| Mode | `time`, `pattern`, `walk`, `blank` | What the LED array shows. `time` is the calibrated word and lights only in RUN. `pattern` shows the fixed word in *Pattern*; `walk` steps one lit bit across; `blank` is off. |
| Pattern | `0x0000`–`0xFFFF` | The word for `pattern` mode. |
| Code | `binary`, `gray` | How the time word is shown ([5.2](#52-the-led-word)). `gray` needs FPGA image 1.1 or later; older images refuse it. |
| Brightness % | 0–100 | LED brightness (sets the LED supply voltage). |
| OLED | on / off | Blanks the OLED, for optical measurements. |
| OLED mode | `clock (large)`, `stack (time x16, small)` | The OLED layouts in [5.1](#51-the-oled). |
| PPS align | on / off | Re-zero the word on every PPS. Leave on. |

Nothing changes until you press **Apply**. A test pattern is labelled
`UNCALIBRATED TEST PATTERN` under the dots.

**Trigger output panel**

![Trigger output panel](img/manual/web-trigger-out.png)

| Control | Effect |
|---|---|
| At UTC | An absolute start time, for example `2026-12-03T02:40:00.250Z`. Leave empty to use *or in ms*. |
| or in ms | Start this many milliseconds from now. |
| Width µs | Pulse width. |
| Period µs | Repeat period; `0` is a single pulse. |
| Count | Number of pulses in a train; empty runs until cancelled. |
| allow uncalibrated | Permit test pulses outside RUN. |

**Schedule** arms it and shows the confirmed plan; **Cancel** disarms. Details in
[6.3](#63-firing-external-equipment-at-a-utc-time-trigger-out).

**Calibration session panel**

![Calibration session panel](img/manual/web-session.png)

*Name* labels the run and *Edges* chooses `rising`, `falling` or `both`. **Start** begins
recording trigger-input edges, **Stop** ends it and shows the first events, and **JSON**
opens the stored record. Details in
[6.4](#64-measuring-a-devices-latency-calibration-sessions).

**Logs**

![Trigger capture log](img/manual/web-timemarks.png)

The *Trigger capture log* lists receiver time marks beside the FPGA's timestamp of the
same edge, with their difference in nanoseconds ([7.4](#74-receiver-time-marks)).
*FPGA event records* lists every PPS and trigger event ([7.5](#75-every-timestamped-event)),
and *Log* shows the firmware's state changes.

## 6. Synchronising external equipment

Pick the method by what the equipment can do:

| The equipment… | Use | Typical precision |
|---|---|---|
| is a camera | The optical word in frame ([6.1](#61-cameras-the-optical-time-word)) | microseconds per frame, camera-limited |
| produces an electrical edge (strobe, sync out, PPS) | Trigger input ([6.2](#62-timestamping-an-external-signal-trigger-in)) | 100 ns tick, ≈ 30 ns RMS per edge |
| accepts an electrical trigger | Trigger output ([6.3](#63-firing-external-equipment-at-a-utc-time-trigger-out)) | starts on an exact 100 ns tick |
| is a computer clock | NTP ([6.5](#65-setting-a-computers-clock-ntp)) | 0.1–1 ms over Wi-Fi |

Always check the device is in RUN first:

```bash
curl -s http://DEV/api/time | jq '{valid,calibrated,utc,uncertainty_ns,lock}'
```

`calibrated: true` means RUN. Timestamps taken outside RUN are marked as such.

### 6.1 Cameras: the optical time word

Put the LED array in the camera's view and every frame carries its own UTC timestamp.

**Setup**

1. Mount the board so its LED rows are **parallel to the sensor's rows** (camera upright,
   board horizontal). Then all sixteen bits of a row are read at the same instant.
2. Use the **shortest exposure** that still gives clean LED levels. Exposure is the main
   limit on precision.
3. Set LED brightness so no LED saturates, and blank the OLED
   (`{"oled":false}`) if its light matters.
4. Fix focus, gain and white balance; turn off any automatic exposure.

**Reading a frame**

- For each LED, measure its brightness between 0 (off) and 1 (fully on).
- High bits read cleanly as 0 or 1 and give the coarse time.
- A bit that flips **during** the exposure reads part-way. Its brightness is the fraction
  of the exposure spent on, which locates the exposure inside the 15.26 µs step.
- Fit one exposure start time to all sixteen brightnesses instead of thresholding and
  reading a binary number. The fit handles carries (many bits changing at once) and
  delivers sub-step precision.
- With `code` set to `gray`, thresholding is safe: read the sixteen LEDs, convert with
  `from_gray`, and the result is within one step even if the frame caught a change. The
  brightness fit works the same way, with each LED's waveform taken from the Gray code.

Simulated precision per row, per frame, from `validation/webcam-method.md`:

| LED brightness noise | 100 µs exposure | 250 µs | 1 ms |
|---|---|---|---|
| 1 % | 0.6 µs | 1.9 µs | 8 µs |
| 2 % | 1.2 µs | 4.7 µs | 21 µs |
| 5 % | 4.1 µs | 13 µs | 69 µs |

**Rolling-shutter sensors** expose each image line at a different time. The four LED rows
sit on four different lines, so they show four different times. Fit a straight line of
decoded time against image line: the **slope is the sensor's line time** and the
**intercept is the frame start in UTC**. After that, every line of every frame has a UTC
timestamp. On a global-shutter sensor the slope reads zero, which is a quick test of the
claim.

**Absolute offset.** The LEDs light a fixed delay after the FPGA's edge (buffer, MOSFET
and LED turn-on). The firmware does not subtract it. For absolute work, measure it once
per unit with a fast photodiode against the PPS and apply it in your analysis. The full
method, camera recommendations, decoder sketch and error budget are in
[`validation/webcam-method.md`](../validation/webcam-method.md).

### 6.2 Timestamping an external signal (trigger in)

Connect the signal to **INPUT**. Every edge is captured by the FPGA against the tick
counter and reported with its UTC time.

```bash
curl -s "http://DEV/api/events?type=trig_rise&since=0&limit=20" \
  | jq '.events[] | {fpga_seq, utc, uncertainty_ns, final}'
```

```json
{ "fpga_seq": 0, "utc": "2026-12-03T02:37:31.684535000Z", "uncertainty_ns": 106.8, "final": true }
```

- `type` is `trig_rise` or `trig_fall`. Both edges are captured by default; change with
  `POST /api/trigger/in {"enabled":true,"both_edges":false}`.
- `fpga_seq` counts edges of that type. A gap means edges were lost (the FPGA's 512-record
  FIFO overflowed); `overflow_before` marks the first event after a loss.
- `final: false` means the time was extrapolated from the last PPS. Read the event again
  a second later: once the next PPS arrives it is interpolated between two pulses and
  becomes `final: true`, with a smaller uncertainty.
- `uncertainty_ns` combines the 100 ns tick, PPS jitter and the receiver's own accuracy
  estimate.
- To wait for the next edge instead of polling, add `wait` (seconds, up to 25):
  `GET /api/events?type=trig_rise&since=<next>&wait=20`.
- For a live feed use the event stream ([7.5](#live-stream)).

The input filter delays the edge by about **0.7 µs** (calculated for a clean 0–5 V drive;
it depends on your source's impedance and edge rate). The firmware removes its own
capture latency but not this analogue delay. Measure it if you need absolute timing
below a microsecond.

The same edge also reaches the GNSS receiver, which timestamps it independently
([7.4](#74-receiver-time-marks)). The two should agree; that agreement is the device's
built-in cross-check.

### 6.3 Firing external equipment at a UTC time (trigger out)

**OUTPUT** produces pulses that start on an exact FPGA tick. Schedule them with
`POST /api/trigger/out`. The device must be in RUN.

When to fire (one of):

| Field | Meaning |
|---|---|
| `"start":"next"` or `"at":"next"` | The next whole UTC second at least 50 ms away. |
| `"at":"2026-12-03T02:40:00.250Z"` | An absolute UTC time (RFC 3339). |
| `"at_unix_ns"`, `"at_gps_ns"` | Absolute time as integer nanoseconds. |
| `"in_ms": 500` | That long from now. |
| `"offset_ns"` | Added to `at`/`start`, for example to lead or lag the second. |

Shape:

| Field | Meaning |
|---|---|
| `width_us` / `width_ns` | Pulse width (default 1000 µs). |
| `period_us` / `period_ns` | Repeat period; 0 or absent is a single pulse. |
| `count` | Number of pulses in a train. May overshoot by one. Absent: runs until cancelled. |

A request less than 50 ms ahead, in the past, or more than 24 h ahead is refused (422).
Outside RUN it is refused (409) unless `"allow_uncalibrated":true` is set for a test.

```bash
# a 1 PPS train aligned to the UTC second, 10 ms wide, until cancelled
curl -s -XPOST http://DEV/api/trigger/out -d '{"start":"next","width_ns":1e7,"period_ns":1e9}'

# four pulses, 250 ms apart, starting on the next second
curl -s -XPOST http://DEV/api/trigger/out -d '{"start":"next","width_us":1000,"period_ns":250000000,"count":4}'

# one 100 µs pulse at an absolute time
curl -s -XPOST http://DEV/api/trigger/out -d '{"at":"2026-12-03T02:40:00.250Z","width_us":100}'

curl -s http://DEV/api/trigger/out          # what is armed, and how many pulses have fired
curl -s -XDELETE http://DEV/api/trigger/out # cancel
```

The reply confirms the plan in ticks and UTC:

```json
{
  "at_utc": "2026-12-03T02:37:43.000000000Z",
  "calibrated": true,
  "lead_ms": 874.0,
  "scheduled": { "at_tick": 126324835, "width_ticks": 10000, "period_ticks": 2500000, "count": 4 }
}
```

Every pulse that actually fires is logged as a `trig_out` event with its UTC time, so
you can confirm what happened rather than what was asked:

```bash
curl -s "http://DEV/api/events?type=trig_out&limit=4" | jq '.events[] | {fpga_seq, utc}'
```

```json
{ "fpga_seq": 0, "utc": "2026-12-03T02:37:43.000000050Z" }
{ "fpga_seq": 1, "utc": "2026-12-03T02:37:43.250000050Z" }
```

**Self-test.** Connect OUTPUT to INPUT with a short SMA cable and schedule a train. Each
pulse appears as a `trig_out` event and, a tick or two later, as `trig_rise` and
`trig_fall` events. This checks both ports and the cable in one step.

### 6.4 Measuring a device's latency: calibration sessions

A session records the trigger-input edges of one measurement run together with the
settings in force, as a single self-describing record. Use it to measure, for example,
the delay between a camera's exposure strobe and the time its driver reports.

```bash
# 1. start: label it and attach any notes you like (stored verbatim)
curl -s -XPOST http://DEV/api/calibration/session \
  -d '{"action":"start","label":"camera A, 250 us exposure","edges":"rising","camera":"IMX296","exposure_us":250}'
# {"calibrated":true,"id":1,"max_events":128}

# 2. run the equipment: its strobe goes to INPUT (optionally fired from OUTPUT)

# 3. stop, wait a second for the last edges to be refined, then fetch every page
curl -s -XPOST http://DEV/api/calibration/session -d '{"action":"stop"}' > /dev/null
sleep 1
o=0; while [ "$o" != null ]; do
  curl -s "http://DEV/api/calibration/session?offset=$o" > session_$o.json
  o=$(jq .next_offset session_$o.json)
done
```

- `edges`: `rising`, `falling` or `both`. `max_events`: up to 128 on the device.
- Each event has `index`, `edge`, `tick`, `utc`, `unix_ns`, `gps_ns`, `uncertainty_ns`
  and `final`.
- The record states whether it can be trusted: `calibrated` (RUN for the whole session),
  `complete`, `discontinuities` (the time association changed), `fifo_overflow`,
  `truncated` (more edges than `max_events`), and `pending_refinement` (events not yet
  final). It also stores the firmware and FPGA versions, the tick rate and the LED
  supply setting.
- One session exists at a time. Starting a new one discards the previous record, so
  fetch it first.

### 6.5 Setting a computer's clock (NTP)

The device answers NTP on UDP port 123 as a **stratum 1** server (reference ID `GPS`)
when its time is locked, and as unsynchronised (stratum 16) otherwise.

```bash
sntp DEV                               # macOS: query the offset
chronyd -Q "server DEV iburst"         # Linux: query
```

To use it permanently, add `server DEV iburst` to `chrony.conf` or the equivalent. The
device's own timestamps are good to microseconds, but Wi-Fi delay limits what the client
sees to roughly **0.1–1 ms**. Use NTP to get a computer's clock close, and the trigger
ports or the LED word for precise work.

## 7. Retrieving GNSS-referenced outputs

Times are given three ways: `utc` (RFC 3339 with nine decimals), `unix_ns` (UTC, integer
nanoseconds since 1970) and `gps_ns` (nanoseconds since 1980-01-06, continuous, no leap
seconds). List endpoints return a `next` cursor: pass it back as `since` to get only new
items.

### 7.1 Current time

```bash
curl -s http://DEV/api/time
```

```json
{
  "valid": true, "calibrated": true, "state": "RUN", "lock": "locked",
  "utc": "2026-12-03T02:37:42.093548797Z",
  "unix_ns": 1796265462093548797, "unix_s": 1796265462.0935488,
  "gps_ns": 1480300680093548797, "gps_week": 2447, "gps_tow_s": 355080.093548797,
  "uncertainty_ns": 1433.3, "method": "extrapolated",
  "leap_seconds": 18, "leap_second_now": false, "ntp_leap_indicator": 0
}
```

This is "now" as the ESP32 handled the request, so `uncertainty_ns` includes its
software clock (a microsecond or so) and the reply still has to cross Wi-Fi. It is right
for logging and sanity checks. For timing an event, use the trigger ports.

`lock` is `locked`, `holdover` (PPS lost, coasting on the oscillator), `unassociated` or
`no_pps`. `utc` reads `23:59:60` during an inserted leap second.

### 7.2 Position, fix and receiver state

```bash
curl -s http://DEV/api/gps | jq '{lat_deg, lon_deg, fix: .nav_pvt.fix_type, sats: .nav_pvt.num_sv,
                                  t_acc_ns: .nav_pvt.t_acc_ns, h_acc_mm: .nav_pvt.h_acc_mm, next_pulse: .tim_tp_next_pulse_utc}'
```

```json
{ "lat_deg": 47.6666666, "lon_deg": -122.3333333, "fix": 3, "sats": 9,
  "t_acc_ns": 20, "h_acc_mm": 2500, "next_pulse": "2026-12-03T02:37:43.000000000Z" }
```

`GET /api/gps` returns the latest decoded receiver messages:

| Field | Contents |
|---|---|
| `nav_pvt` | Position (`lat_e7`, `lon_e7`, `height_mm`, `hmsl_mm`), accuracies (`h_acc_mm`, `v_acc_mm`, `t_acc_ns`), `fix_type` (3 = 3D), `num_sv`, date and time, validity flags. `lat_deg`/`lon_deg` are the same position in degrees. |
| `tim_tp` | The receiver's description of the **next** pulse: week, time of week, and `q_err_ps` (the pulse's quantisation error). `q_err_applied` is `false`: the firmware logs it but does not apply it. |
| `nav_timegps`, `nav_timeutc`, `nav_timels` | GPS time, UTC, and the leap-second count with any pending change. |
| `configuration` | The receiver set-up transaction, the receiver's firmware version, and the antenna cable delay and pulse delay as read back. |
| `nmea`, `parser`, `tm2_messages` | Counters for diagnostics. |

`POST /api/gps/reconfigure` repeats the receiver set-up.

### 7.3 Raw receiver messages

For archiving or independent analysis, the raw UBX frames (TIM-TP, TIM-TM2, NAV-PVT,
NAV-TIMEGPS, NAV-TIMELS) are kept in a short ring:

```bash
curl -s "http://DEV/api/gps/raw?since=0" | jq '.frames[0]'
```

```json
{ "seq": 40, "rx_us": 16241888, "class": 1, "id": 7, "len": 92, "payload_hex": "58132a15ea070c03…" }
```

`class`/`id` are the UBX message class and ID (here 0x01 0x07, NAV-PVT). `rx_us` is the
device's uptime in microseconds when the frame arrived. The ring holds only the **12 most
recent** frames (a few seconds' worth), so poll with `since=<next>` about once a second to
capture them all.

### 7.4 Receiver time marks

The trigger input also drives the receiver's EXTINT pin, so the **receiver timestamps
each edge itself** (UBX-TIM-TM2), independently of the FPGA and the oscillator. The
firmware pairs each receiver time mark with the FPGA's record of the same edge.

```bash
curl -s "http://DEV/api/timemarks?since=0&limit=5"
curl -s "http://DEV/api/timemarks?since=$next&wait=20"   # block until the next one
```

```json
{
  "seq": 16, "status": "matched", "time_base": "gnss", "time_valid": true,
  "count": 21, "skipped_edges": 0, "acc_est_ns": 20,
  "rising":  { "week": 2447, "tow_ms": 355101884, "sub_ns": 535000, "utc": "2026-12-03T02:38:03.884535000Z" },
  "falling": { "week": 2447, "tow_ms": 355101894, "sub_ns": 535000, "utc": "2026-12-03T02:38:03.894535000Z" },
  "fpga":    { "seq": 18, "tick": 335170194, "utc": "2026-12-03T02:38:03.884535000Z", "delta_ns": 0 }
}
```

- `rising` / `falling`: the receiver's times for the edges, with its accuracy estimate
  `acc_est_ns`.
- `fpga`: the FPGA's timestamp of the same rising edge, and `delta_ns` = FPGA − receiver.
  On hardware this difference is the direct comparison of the two timing paths.
- `status`: `matched` (paired by edge count and by time), `matched_by_count`,
  `unmatched` (no FPGA record, for example an edge before the FPGA was capturing),
  `count_mismatch`, or `no_valid_time`.
- `skipped_edges`: the receiver reports only the **last** edge in each of its
  measurement periods. Faster inputs are still all captured by the FPGA (use
  `/api/events`), but the receiver skips some, and this says how many.
- The response's `join` block totals each status.
- `limit` is at most 32 per request; page with `since=<next>`. The device keeps the last
  64 time marks.

Use time marks when you want a timestamp that does not depend on the oscillator or the
firmware's model, or to audit the FPGA's timestamps. Use events when you need every edge.

### 7.5 Every timestamped event

All FPGA records, in order: each PPS, each trigger-input edge, each trigger-output pulse.

```bash
curl -s "http://DEV/api/events?since=0&limit=32"
curl -s "http://DEV/api/events?type=pps&limit=2" | jq '.events[] | {pps_count, tick, utc, uncertainty_ns}'
```

```json
{ "pps_count": 1, "tick": 6324832,  "utc": "2026-12-03T02:37:31.000000000Z", "uncertainty_ns": 106.8 }
{ "pps_count": 2, "tick": 16324832, "utc": "2026-12-03T02:37:32.000000000Z", "uncertainty_ns": 106.8 }
```

- `type` filter: `pps`, `trig_rise`, `trig_fall`, `trig_out`.
- `tick` is the raw 100 ns counter value. The difference between consecutive PPS ticks is
  the oscillator's measured frequency (here exactly 10 000 000).
- `method`: `interpolated` (between two pulses), `extrapolated` or `holdover`.
- The device keeps the last **96** events. The response gives `first` (oldest `seq` still
  held), `evicted` and `fifo_overflows`, so a logger can tell whether it missed anything.
  `limit` is at most 48.

#### Live stream

`GET /api/stream` is a Server-Sent Events feed, so a client receives items as they
happen without polling:

```bash
curl -N "http://DEV/api/stream?since=0"       # receiver time marks
curl -N "http://DEV/api/stream?events=1"      # and every FPGA event
```

Events are named `timemark` and `fpga`, carry the same JSON as the list endpoints, and
are followed by a keep-alive comment every 15 s. The device supports **one** stream at a
time, and the web page uses it: close the page before starting your own.

### 7.6 Timebase health

`GET /api/status` returns everything at once. The parts that describe the timebase:

```bash
curl -s http://DEV/api/status | jq '{state, fault, time: (.time | {lock, uncertainty_ns, qualified, model})}'
```

| `time.model` field | Meaning |
|---|---|
| `est_hz`, `freq_offset_ppb`, `freq_sigma_ppb` | The oscillator's measured frequency and its error from 10 MHz. |
| `jitter_rms_ns` | Scatter of the PPS against the fitted line. |
| `consecutive_good`, `total_pps`, `missed_pps`, `rejected_intervals` | PPS bookkeeping. |
| `generation` | Increments if the device had to re-establish which second is which. A change during a measurement means a discontinuity. |
| `last_q_err_ps`, `receiver_tacc_ns` | The receiver's latest quantisation error and accuracy estimate. |

A simple logger for a long run records `/api/status` every few seconds and `/api/events`
by cursor.

## 8. Accuracy and limits

Figures are for revision A as built (10 MHz ticks). Sources and derivations are in
[`validation/calibration-strategy.md`](../validation/calibration-strategy.md).

| Quantity | Value | Limited by |
|---|---|---|
| GNSS pulse | 30 ns RMS (receiver data sheet) | the receiver |
| Tick | 100 ns | the oscillator frequency on this revision |
| One trigger-input edge | ≈ 30 ns RMS | tick quantisation |
| Repeated edges, averaged | ≈ 3 ns after 100 | then the GNSS bias |
| Trigger output | starts on an exact tick | — |
| LED word, one bit transition | ≈ 30–45 ns, plus a fixed LED delay | tick, PPS jitter |
| A camera reading the word | ≈ 0.6–5 µs per row per frame | the camera's exposure and noise |
| NTP over Wi-Fi | ≈ 0.1–1 ms | Wi-Fi delay |
| Holdover, 1 hour without GNSS | ≈ 0.3–4 µs | oscillator temperature |

Not yet compensated by the firmware, so include them in absolute work:

- the **LED turn-on delay** (optical output);
- the **trigger-input filter delay** (about 0.7 µs);
- the receiver's pulse **quantisation error** (logged, not applied);
- **antenna cable delay** beyond the value configured in the receiver.

Other limits:

- The LED word is shown only in RUN. In holdover the display blanks.
- The FPGA's FIFO holds 512 records and the firmware keeps the last 96 events (64 time
  marks, 128 session events). A logger must read faster than the edges arrive, or use a
  session; losses are reported, never silent.
- The receiver reports one time mark per measurement period; faster edges are counted as
  skipped.
- Settings (display mode, brightness, trigger plan) are not saved across a restart. Saved
  Wi-Fi networks are.
- The web server serves two requests at a time.

## 9. Faults and troubleshooting

A fault shuts the loads down in a safe order and is shown on the OLED (inverse video) and
in `GET /api/status` as `fault`. Faults marked *latched* stay until cleared:

```bash
curl -s -XPOST http://DEV/api/power -d '{"action":"clear_fault"}'
```

| Fault | Meaning | What to do |
|---|---|---|
| `pd_unreadable`, `pd_lost` | The USB-C source went away or cannot be read. | Clears itself when a stable 5 V source of 1.5 A or more returns. Try another supply or cable. |
| `pd_over_voltage` | The source is supplying more than 5 V. | Use a different supply. |
| `ocxo_no_clock` | No 10 MHz at the FPGA within 2 s of turning the oscillator on. | Most often the compute module is not fully seated on the FPGA-end connector. Power off, press both ends of the module down, power on. |
| `gps_no_response` | The receiver did not answer. | Power-cycle. If it persists, the receiver or its supply needs attention. |
| `over_current` *(latched)* | Switched current above 1.0 A. | Disconnect anything on the ports, clear the fault. |
| `load_rail_anomaly` | The switched rail drew too much at turn-on. | Power-cycle; check for shorts. |
| `fpga_load`, `fpga_abi`, `fpga_lost` *(lost is latched)* | The FPGA did not load, or stopped answering. | Reseat the module; power-cycle. |

Other symptoms:

| Symptom | Likely cause |
|---|---|
| Stuck in `POWER_AUTHORIZED` | The USB-C source does not offer 5 V at 1.5 A or more over USB Power Delivery. |
| Stuck in `TIME_ACQUIRE`, LED word dark | No GNSS time yet. Check the antenna and its sky view; a cold start can take several minutes. |
| Not on the network; `StratumZero-XXXXXX` is visible | None of the saved networks is in range, or a password is wrong ([4](#4-network-setup)). |
| Wi-Fi drops when the oscillator turns on | The oscillator's 10 MHz edges interfere with the 2.4 GHz antenna. Move the Wi-Fi antenna and its cable away from the oscillator end of the board. |
| `503 busy` from the API | More than two requests in flight. Close extra copies of the web page; poll less often. |
| Trigger input shows nothing | Check the level (threshold 2.5 V) and that capture is enabled (`GET /api/trigger/in`). Pulses shorter than about a microsecond are filtered out. |
| Trigger output refused with 409 | The device is not in RUN. |

`GET /api/log` returns the recent log lines and every state transition with its reason.

## 10. Maintenance

**Restart.** `POST /api/system/reboot` shuts down in order, then restarts. Allow three
minutes for warm-up.

**Firmware update.** Each release has a firmware image and a small update tool,
`sz-update`, for macOS, Linux and Windows:

```bash
sz-update DEV stratumzero-firmware-v1.2.3.bin
```

Example output:

```text
Image: stratumzero-device 1.2.3+524c0ff (1359 KB)
Device 192.168.1.159:
  firmware  stratumzero-device 1.2.2+01a5cae
  slot      ota_0 (valid)
  state     RUN
Uploading  100 %
Uploaded and verified by the device in 21 s. It is restarting.
Updated. Device 192.168.1.159:
  firmware  stratumzero-device 1.2.3+524c0ff
  slot      ota_1 (valid)
  state     OCXO_WARMING
Allow about 3 minutes for the oscillator to warm up before the time is valid.
```

- The tool checks that the file is StratumZero firmware before sending anything, and does
  nothing if the device already runs that version.
- The firmware image includes its matching FPGA image, so one file updates both.
- The device keeps two firmware slots. The update goes into the spare one; if the new
  firmware does not reach the network, the device **goes back to the previous firmware by
  itself** at its next restart, and the tool reports that.
- `sz-update DEV` on its own shows what a device is running.
- Saved Wi-Fi networks survive an update. Display and trigger settings return to their
  defaults, as after any restart.

Without the tool, the same update is one request:
`curl --data-binary @stratumzero-firmware-v1.2.3.bin http://DEV/api/ota`.
To build the image yourself, see `firmware/README.md`.

**Diagnostics.** `GET /api/system` reports free memory, the last reset reason and
counters. If the firmware has crashed, `GET /api/coredump` holds the dump for analysis
(`firmware/README.md`).

**Before handing the device to someone else**, erase the saved Wi-Fi networks:

```bash
curl -s -XPOST http://DEV/api/wifi -d '{"clear":true}'
```

The device reboots into its own access point. Saved networks are the only user settings
it stores.

**Backup cell.** Replace the ML1220 if cold starts become slow after short power-offs.

## 11. API quick reference

All under `http://DEV`. JSON in and out. Errors are `{"error":"…"}` with status 400 (bad
input), 409 (not allowed in this state), 422 (time out of range) or 503 (busy).
The complete field-by-field reference is in [`firmware/README.md`](../firmware/README.md).

| Endpoint | Purpose |
|---|---|
| `GET /api/status` | Everything: state, fault, power, FPGA, GNSS, time model, display, triggers. |
| `GET /api/time` | Current UTC, GPS time, uncertainty, lock. |
| `GET /api/gps` | Position, fix, latest receiver messages, receiver configuration. |
| `GET /api/gps/raw?since=N` | Raw UBX frames. |
| `POST /api/gps/reconfigure` | Repeat the receiver set-up. |
| `GET /api/timemarks?since=N&limit=M&wait=S` | Receiver time marks paired with FPGA records. |
| `GET /api/events?since=N&limit=M&type=T&wait=S` | PPS, trigger-in and trigger-out events. |
| `GET /api/stream[?since=N&events=1]` | Live Server-Sent Events feed. |
| `GET` / `POST` / `DELETE /api/trigger/out` | Read, schedule, cancel output pulses. |
| `GET` / `POST /api/trigger/in` | Input capture on/off, one or both edges. |
| `GET` / `POST /api/calibration/session` | Start, stop and fetch a measurement session. |
| `GET` / `POST /api/display` | LED mode, code (binary or Gray), pattern and brightness; OLED on/off, contrast and mode. |
| `POST /api/power` | `clear_fault`, `shutdown`, `start`. |
| `GET` / `POST /api/wifi` | Saved networks. |
| `GET /api/log`, `GET /api/oled` | Log and state history; a text picture of the OLED. |
| `GET /api/system`, `POST /api/system/reboot` | Memory and reset reason; restart. |
| `GET` / `POST /api/ota` | Running image; upload a new one. |
| NTP, UDP 123 | Stratum 1 time service. |
