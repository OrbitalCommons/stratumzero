# Flagship Technical Post Draft: Measuring True Camera Latency & Rolling Shutter Against UTC

Use this as a blog post on `orbitalcommons.github.io`, adapted for **Show HN**,
**ROS Discourse**, **LinkedIn**, **X/Twitter**, and **Time-Nuts**. Fill in the
`[MEASURED]` cells once you shoot 5–8 real cameras side-by-side against a locked
StratumZero unit.

---

## Title Options

- **HN / Technical Blog:** *We pointed 8 cameras at a 15 µs GNSS optical clock to measure their true UTC latency and rolling shutter*
- **ROS Discourse:** *Measuring true glass-to-ROS-timestamp camera latency and rolling shutter to ~5 µs with an open-source GNSS LED clock*
- **LinkedIn / X Hook:** *Your camera timestamp is probably lying by 15–80 ms. Here is what happened when we pointed 8 robotics, industrial, and cinema cameras at a GNSS-disciplined 15.26 µs Gray-code LED clock.*

---

## Draft Body

### 1. The Timestamp Lie Every Vision Team Discovers Late

If you build multi-camera rigs, visual-inertial odometry, LiDAR-camera fusion,
satellite trackers, or virtual-production stages, you eventually notice that
synchronizing your host computer with PTP or NTP solves only half the problem.

The host timestamp tells you when a USB packet, MIPI interrupt, or GigE buffer
landed in software. It does **not** tell you:

1. **Glass-to-timestamp latency** — how many milliseconds earlier the photons actually hit the sensor.
2. **Rolling-shutter readout time** — how much later the bottom of the frame was exposed than the top.
3. **Inter-frame jitter** — whether your camera’s pipeline delay is constant or wanders by 5–20 ms under load.

Every lab ends up wasting weeks hacking together an Arduino, an LED, and a GPS PPS
wire—only to discover that 1 Hz blinking doesn't give sub-millisecond single-frame
resolution, and binary LEDs glitch whenever an exposure straddles a bit carry
(`0x7FFF → 0x8000`).

### 2. The Measurement Setup: StratumZero in Gray-Code Mode

We built **StratumZero** to solve this cleanly: a u-blox MAX-M10S GNSS receiver and a
10 MHz OCXO feed an iCE40UP5K FPGA (100 ns ticks) that drives **four identical vertical
rows of 16 LEDs** across the front panel, showing `floor(65536 × fraction of the UTC second)`.

- **Optical resolution:** `1 / 65536 s = 15.26 µs` per step (30–45 ns edge jitter).
- **Reflected Gray code (`code=gray`):** Only **one** LED column transitions per step. Even if a camera exposure straddles a transition, the decoded word can never be off by more than 1 LSB (no catastrophic `0x7FFF → 0x8000` half-second glitches).
- **Four vertical rows (36 mm tall, 12 mm pitch):** Because all four rows display the exact same UTC word simultaneously, a **global-shutter** camera reads the same Gray word on all four rows, while a **rolling-shutter** camera reads progressively later words from top to bottom—directly measuring the sensor’s exact line readout rate in a single frame.
- **Hardware-only timing path:** The FPGA alone touches the LEDs and the SMA trigger ports; Wi-Fi and the web server are completely out of the timing path, and the LEDs blank automatically if GNSS lock drops.

```bash
# Put StratumZero into reflected Gray code and stack OLED mode, and log a session
DEV=192.168.1.159
curl -s -XPOST "http://$DEV/api/display" -d '{"mode":"time","code":"gray","oled_mode":"stack","brightness_pct":60}'
curl -s -XPOST "http://$DEV/api/calibration/session" -d '{"action":"start","label":"camera-shootout"}'
```

### 3. Decoding a Frame in 25 Lines of Python

Once you sample the 4×16 LED centroids in a captured frame (or detect them
automatically using StratumZero’s optional AprilTags), turning a row’s 16-bit
Gray word into fractional UTC seconds and rolling-shutter readout time takes
a few lines of Python:

```python
import numpy as np

def from_gray(g: int) -> int:
    b = g
    while (g := g >> 1):
        b ^= g
    return b

def decode_rows(row_intensities: np.ndarray, row_y_px: np.ndarray, frame_height_px: int):
    """
    row_intensities: shape (4, 16) normalized LED brightness (bit 15 on left -> bit 0 on right)
    row_y_px:        shape (4,) vertical pixel coordinate of each of the 4 LED rows
    """
    row_times_s = []
    for row in row_intensities:
        # Threshold bits whose duty cycle isn't blurred by the exposure window
        bits = (row > 0.5).astype(int)
        gray = sum(int(b) << (15 - i) for i, b in enumerate(bits))
        row_times_s.append(from_gray(gray) / 65536.0)

    row_times_s = np.array(row_times_s)
    # Handle second rollover if rows straddle 0.999... -> 0.000...
    if np.ptp(row_times_s) > 0.5:
        row_times_s = np.where(row_times_s < 0.5, row_times_s + 1.0, row_times_s)

    # Linear fit: t(y) = t0 + slope * y  ->  full-frame rolling shutter = slope * H
    slope_s_per_px, t_top_s = np.polyfit(row_y_px, row_times_s, 1)
    full_frame_readout_ms = slope_s_per_px * frame_height_px * 1e3
    return t_top_s, full_frame_readout_ms
```

Subtract `t_top_s` (plus the integer UTC second read from the `stack`-mode OLED or NTP-synced host) from your camera’s reported frame timestamp, and you have the **exact glass-to-timestamp pipeline latency** in microseconds.

### 4. Benchmark Results *(fill with measured captures before publishing)*

All cameras captured 100 frames on the same PTP/NTP-synced host at `1/2000 s` (500 µs) exposure (or shortest clean exposure), pointed at StratumZero in `gray` mode:

| Camera | Shutter Type | Interface | Mean Glass-to-Timestamp Latency | Latency Jitter (1σ) | Measured Full-Frame Readout |
|---|---|---|---|---|---|
| Basler / FLIR GigE *(model)* | Global | GigE / PTP | `[XX.XX ms]` | `[±0.XX ms]` | `0.00 ms` (global) |
| Raspberry Pi Global Shutter | Global | MIPI CSI | `[XX.XX ms]` | `[±0.XX ms]` | `0.00 ms` (global) |
| Intel RealSense D435 / D455 | Global (IR) / Rolling (RGB) | USB 3 | `[XX.XX ms]` | `[±X.XX ms]` | `[XX.X ms]` |
| Luxonis OAK-D *(model)* | Global / Rolling | USB / PoE | `[XX.XX ms]` | `[±X.XX ms]` | `[XX.X ms]` |
| Sony FX3 / A7S III *(24/60p)* | Rolling | HDMI / SDI / Card | `[XX.XX ms]` | `[±X.XX ms]` | `[8.7 ms]` *(verify)* |
| GoPro Hero *(model)* | Rolling | Card / USB | `[XX.XX ms]` | `[±X.XX ms]` | `[XX.X ms]` |
| iPhone *(model, 60 fps)* | Rolling | Internal | `[XX.XX ms]` | `[±X.XX ms]` | `[XX.X ms]` |
| Logitech / USB UVC Webcam | Rolling | USB 2 | `[XX.XX ms]` | `[±X.XX ms]` | `[XX.X ms]` |

*(Include 2–3 cropped frame photos: (1) a global-shutter frame where all 4 rows read the identical Gray word, (2) a rolling-shutter frame where you can visibly see the lower bits walk across the 4 rows from top to bottom, and (3) a histogram of pipeline latency jitter across 100 frames.)*

### 5. What Surprised Us

- **[Finding 1 — e.g., USB webcam / UVC latency]:** `[Exact measured ms and jitter — why software timestamps can't be trusted without calibration.]`
- **[Finding 2 — e.g., "Hardware-triggered" camera delay]:** `[Using StratumZero's SMA trigger-out on an exact UTC tick vs. the optical LED word in the resulting image directly exposes the trigger-to-exposure latency of the camera itself.]`
- **[Finding 3 — Rolling-shutter precision]:** `[Comparing measured row-to-row readout time against manufacturer spec sheets.]`

### 6. Open Source + Hardware Availability

Everything in StratumZero—KiCad schematics, Verilog FPGA gateware, Rust firmware,
3D-printed and CNC aluminum enclosures, and the user manual—is MIT open source:
`https://github.com/OrbitalCommons/stratumzero`

If your lab would rather spend 10 minutes measuring cameras than 4 weeks building a
GNSS FPGA clock: we are releasing **50 serialized Early Access units (`SZ-A-0001`–`SZ-A-0050`)
at \$3,000** before moving to our **\$6,000 CNC Aluminum Pro Edition** with 2-year
traceable calibration. Datasheets, sole-source procurement docs, and reservations:
`[link to reservation page / email]`.

---

## Short Social Cut (LinkedIn / X Thread — 4 Posts)

1. **Post 1 (with 20-sec video of rolling shutter bending the 4 LED rows):**
   > Your camera’s frame timestamp is almost certainly lying by 15–80 ms—and PTP/NTP won’t catch it.
   > We pointed [N] robotics, industrial, and cinema cameras at a GNSS-disciplined 15.26 µs Gray-code LED clock (StratumZero) to measure true glass-to-UTC latency and rolling shutter. Thread + numbers ↓
2. **Post 2 (results table screenshot):**
   > Here’s the raw data across [N] cameras (100 frames each, 15.26 µs optical steps, reflected Gray code so straddled exposures never glitch). The worst offender had `[XX ms]` latency and `[±X ms]` jitter; even the global-shutter industrial camera had `[X.X ms]` fixed offset.
3. **Post 3 (how rolling shutter falls out of one frame):**
   > Because StratumZero displays the same 16-bit UTC word on 4 vertical rows (36 mm tall), a global shutter reads 4 identical rows—and a rolling shutter literally draws its own readout slope across the image. 25 lines of Python recovers exact ms/frame.
4. **Post 4 (open source + Early Access link):**
   > Full schematics, iCE40 gateware, Rust firmware, and decoder are MIT open source (`github.com/OrbitalCommons/stratumzero`). We’re building 50 Early Access units at \$3k before moving to the \$6k CNC aluminum Pro + traceable-cal edition—datasheet & PO info here: `[link]`.
