# Webcam method: testing, validating and calibrating with a camera

How to use a camera that looks at the calibrator's 4 × 16 LED word to:

1. validate the calibrator itself;
2. calibrate external devices (cameras, sensors, computers) against UTC.

The method is quantitative. Every number is labelled as **verified** (with its
source), **calculated** (from stated inputs), or an **assumption** to be replaced
by a measurement.

Related: [master clock](master-clock.md), [test plan](test-plan.md), [adapter boards](adapter-boards.md).

---

## 1. What the camera sees

| Feature | Value | Source |
|---|---|---|
| Display | 16 columns × 4 rows of green 1206 LEDs (YLED1206G, LCSC C30584801). **All four rows show the same 16-bit word**; no multiplexing | board README, `timing-and-displays.md` |
| Bit order | Bit 15 at the left (x = 32 mm) through bit 0 at the right (x = 122 mm). Column pitch **6 mm**, span 90 mm | PCB positions extracted from `calibrator.kicad_pcb` |
| Row positions | y = 48, 60, 72, 84 mm. Row pitch **12 mm**, span 36 mm | same |
| Case windows | 64 × Ø4.0 mm clear discs, 0.6 mm thick, each over a dark Ø4.4 mm light tube (no bleed between bits) | `case/README.md` (bp-test) |
| Word | `W = floor(frac_second × 65536) & 0xFFFF`, natural binary. Rising logic = LED on | `timing-and-displays.md` |
| LSB | 1/65536 s = **15.2587890625 µs** | same |
| PPS LED D74 | Driven directly by MAX-M10S TIMEPULSE through 1 kΩ; 100 ms pulse when locked. Visible through the Ø3.5 mm window in the **right** wall between J7 and J5 | `gps-reference-review.md`, `case/README.md` |
| OLED | Human date/time only, not calibrated. Blank it during captures (`display off`) | `timing-and-displays.md` |
| Brightness | LED_VDD = 4.67 V − 0.540·V_DAC. Code 0 ≈ 4.2 mA/LED, code 4095 ≈ 0.4 mA. Change only between runs, and record it | board README |

### Time structure of each bit (calculated)

Bit *k* is high during the **second half** of every period `P_k = 2^(k+1)` LSB.
So it is a square wave with half-period `h_k = 2^k × 15.2588 µs`, and
it changes state at times that are integer multiples of `h_k` after the second.

| bit | half-period h_k | bit | half-period h_k |
|---|---|---|---|
| 0 | 15.26 µs | 8 | 3.906 ms |
| 1 | 30.52 µs | 9 | 7.813 ms |
| 2 | 61.04 µs | 10 | 15.63 ms |
| 3 | 122.1 µs | 11 | 31.25 ms |
| 4 | 244.1 µs | 12 | 62.5 ms |
| 5 | 488.3 µs | 13 | 125 ms |
| 6 | 976.6 µs | 14 | 250 ms |
| 7 | 1.953 ms | 15 | 500 ms |

**The second boundary is the most useful event.** At `W: 0xFFFF → 0x0000` all
64 LEDs switch **off** at once. One LSB later (`0x0001`), bit 0 switches on. A
photodiode over *any* LED therefore sees an edge at the UTC second plus a known
multiple of `h_k`. This is the camera-free ground truth used in §7.

---

## 2. Camera physics

### 2.1 Exposure integration

A pixel integrates light over its exposure window `[t_s, t_s + T_e)`. For an LED
of bit *k*, the normalised integrated intensity is

```
I_k(t_s, T_e) = (1/T_e) ∫_{t_s}^{t_s+T_e} b_k(t − δ_LED) dt ,   0 ≤ I_k ≤ 1
```

Here `δ_LED` is the electrical-to-optical delay of the display: FPGA register →
SN74LVC541 → AO3400A → LED. It is measured with a photodiode (§7.1).

The integral has a closed form. Let `H_k(t) = ∫_0^t b_k` and `n = floor(t/P_k)`.
Then `H_k(t) = n·P_k/2 + max(0, t − n·P_k − P_k/2)`.

Consequences:

- Bits with `h_k ≫ T_e` read as clean 0 or 1, unless one of their edges falls
  inside the exposure. In that case `I_k` equals the fraction of the exposure
  after (or before) the edge. **That fraction is the sub-LSB time information.**
- Bits with `h_k ≲ T_e/2` average toward 0.5. They still constrain the fit
  weakly through their exact fractional value.
- Because all 16 intensities are a deterministic function of `t_s`, the decoder
  fits `t_s` directly (§5). It does not threshold bits and read a word, so the
  binary carry problem (many bits changing at once) becomes extra information
  rather than an error source.

**Simulated decode precision per row, per frame (calculated).** This uses the
fitter in §10, 200 random frames per cell, Gaussian intensity noise, and the
exact exposure model:

| intensity noise σ_I | T_e = 100 µs | 250 µs | 1 ms | 4 ms |
|---|---|---|---|---|
| 1 % | 0.60 µs RMS | 1.85 µs | 8.1 µs | 33 µs |
| 2 % | 1.24 µs | 4.7 µs | 21 µs | 67 µs |
| 5 % | 4.1 µs | 13 µs | 69 µs | 215 µs |

Rule of thumb: `σ_t ≈ 0.6 µs × (σ_I/1 %) × (T_e/100 µs)^~1.3`.

**Exposure time is the dominant design variable. Use the shortest exposure that
gives σ_I ≲ 2 %.** For a global shutter, averaging four rows improves this by
about √4. Averaging N frames improves the *mean* by √N until systematics take over.

### 2.2 Rolling shutter

In a rolling-shutter sensor, image line *y* is exposed over
`[t_0 + y·t_line, t_0 + y·t_line + T_e)`. Here `t_line` is the line readout time.
Typical values are ~15–30 µs for a 1080p30 sensor (assumption; measure it).

The four display rows sit at four different image lines (`y_r`), so they sample
four different times:

```
t_s(r) = t_0 + y_r · t_line
```

- With the display filling ~120 mm of a 1280-px-wide frame (~10 px/mm), the rows
  are ~120 px apart. Row-to-row, `Δt = 120 · t_line` ≈ 1.8–3.6 ms. This is
  hundreds of LSBs, so it is easily resolved.
- **Line time measurement:** a straight-line fit of the four decoded `t_s(r)`
  against `y_r` gives `t_line` (slope) and `t_0` (intercept, the frame start).
  At 1 µs per row and 360 px lever arm, a single frame gives `t_line` to ~3 ns/line
  (calculated). Average over frames.
- Each Ø4 mm LED covers ~40 image lines. Inside one blob, intensity changes
  line by line when a bit edge falls inside the window. Fit per line for an extra
  internal check of `t_line`.
- **Orientation matters.** Keep the display rows parallel to the sensor rows, with
  the camera upright and the board horizontal. Then all 16 bits of a row are read
  at the same time. If the camera is rotated 90°, each bit is sampled at a
  different time. The model can still handle that, but the coarse decode becomes
  fragile.
- For a global-shutter camera, check that `t_line` = 0 ± measurement noise. This
  is an acceptance test for the "global shutter" claim.

### 2.3 Frame timing chain

```mermaid
sequenceDiagram
    participant UTC as UTC (reference PPS)
    participant CAM as Camera sensor
    participant USB as UVC / USB
    participant HOST as Host (PTP-disciplined clock)
    UTC->>CAM: (optional) hardware trigger at known UTC + delay
    Note over CAM: exposure start t_s (global) or t_0 + y·t_line (rolling)<br/>exposure length T_e
    CAM->>USB: readout, compression (MJPEG), transfer
    USB->>HOST: buffer timestamp (V4L2: CLOCK_MONOTONIC, SOE/EOF flag)
    HOST->>HOST: application receive time (CLOCK_REALTIME = UTC via PTP)
    Note over HOST: latency = t_host − t_s(decoded)
```

The decoded LED word gives `t_s` as **UTC fraction-of-second, independent of the
camera**. That is the core idea. The camera does not have to be calibrated in
order to read the time. Calibration questions are only about how `t_s` relates
to the camera's trigger, strobe and host timestamps.

The integer second is not in the word. Resolve it from the host clock, which must
be within ±0.5 s of UTC (any NTP sync is enough), or from the DUT SSE stream.

---

## 3. Camera settings

| Setting | Value | Why |
|---|---|---|
| Exposure mode | **Manual** (V4L2 `auto_exposure` = 1 "Manual Mode"; OpenCV `CAP_PROP_AUTO_EXPOSURE` = 1 on V4L2, 0.25 on some builds) | Auto exposure changes T_e between frames |
| Exposure time | **≤ 250 µs, ideally 100 µs.** V4L2 `exposure_time_absolute` is in **100 µs units**, so the UVC minimum is usually 1 (= 100 µs). Some cameras go lower through vendor extension units | §2.1 table |
| Gain | Raise until the brightest LED is at ~70–85 % of full scale. Never saturate | Saturation clips `I_k` and breaks the model |
| Gamma / contrast / sharpness | Gamma = 1 (or the lowest) and sharpening off, if exposed. Otherwise calibrate the response (§5.2) | `I_k` must be linear in light |
| White balance / colour | Manual and fixed. **Monochrome sensors preferred.** On colour sensors use the green channel only | Bayer demosaic mixes neighbours |
| Low-light compensation / "exposure priority" / backlight | **Off** | These silently lower the frame rate or stretch exposure |
| Power-line frequency | Off/disabled | It can lock exposure to 1/100 or 1/120 s multiples |
| Format | Uncompressed (YUYV/GREY) if the rate is adequate. Otherwise MJPEG at the highest quality | MJPEG blocking adds ~1–2 % photometric noise on small blobs (assumption) |
| Resolution / ROI | Enough for ≥ 20 px across each LED window. Smaller modes give higher fps | Photometric SNR |
| Focus | Manual, focused on the window plane. Slight defocus (blob ~1.3× window) is fine and reduces pixel-response non-uniformity | |
| Frame rate | Fixed. Record the actual rate (from frame timestamps), not the nominal one | |

Linux check: `v4l2-ctl -d /dev/video0 --list-ctrls-menus`, then `--set-ctrl=auto_exposure=1,exposure_time_absolute=1`.
Read the controls back after streaming starts, because some cameras reset them.

## 4. Recommended cameras

| Camera | Shutter | Rate (vendor) | Trigger / strobe | Interface | Approx. price | Role |
|---|---|---|---|---|---|---|
| **Arducam B0332**, OV9281 1 MP mono, 1280×800, M12 70° lens, no IR filter | **Global** | MJPG 120 fps @ 1280×800; 210 fps @ 640×400; YUY2 only 10 fps @ 1280×800 | "Reserved external trigger ports, support trigger via external signal". Levels and pins **unverified** (Arducam docs returned 403) | **UVC**, USB 2.0, 200 mA | €56.90 incl. VAT (welectron) | **Primary validation camera.** Mono, global shutter, cheap, UVC |
| Raspberry Pi Global Shutter Camera, Sony IMX296 1.6 MP, 3.45 µm, C/CS mount | **Global** | 60 fps @ 1456×1088 | **Documented XTR trigger: 1.8 V input; exposure = low-pulse width + 14.26 µs.** Needs R11 removed if Q2 is fitted. Enable with `echo 1 > /sys/module/imx296/parameters/trigger_mode` | CSI-2 (Raspberry Pi 4/5), not UVC | ~$50 + lens + Pi (unverified) | **Hardware-triggered reference camera** (method §6.2) |
| Teledyne FLIR Blackfly S **BFS-U3-04S2M-C**, Sony IMX287, mono | **Global** | 522 fps | Opto-isolated in/out plus non-isolated bidirectional GPIO. Can output ExposureActive | USB3 Vision (Spinnaker), not UVC | $361 (search snippet; verify) | **Upgrade instrument.** Its strobe output timestamped by DUT J6 measures exposure directly (§6.3) |
| ELP USBFHD08S (OV4689) | **Rolling** | MJPEG 1080p60, 720p120, **640×360 @ 260 fps** | None | UVC, USB 2.0 | ~$100–240 depending on lens | Exercise and validate the rolling-shutter decoder; typical "device to calibrate" |
| Any commodity 30/60 fps UVC webcam (e.g. Logitech C920 class) | Rolling | 30–60 fps | None | UVC | ~$50–80 | Example **external device** whose latency is measured (§8.2); not a validation instrument |

Sources (retrieved 2026-10-20):
- Arducam B0332: https://www.arducam.com/product/arducam-120fps-global-shutter-usb-camera-board-1mp-720p-ov9281-uvc-webcam-module-with-low-distortion-m12-lens-without-microphones-for-computer-laptop-android-device-and-raspberry-pi/ and https://www.welectron.com/Arducam-B0332-120fps-Global-Shutter-USB-Camera-Board
- Arducam trigger doc (blocked to fetch): https://docs.arducam.com/USB-Industrial-Camera/Connect-and-Sync-Multi-Stereo-Cameras/Hardware-Trigger-with-External-Signal/
- Raspberry Pi GS camera and XTR: https://www.raspberrypi.com/documentation/accessories/camera.html
- Blackfly S BFS-U3-04S2: https://softwareservices.flir.com/BFS-U3-04S2/latest/Model/spec.html, https://www.edmundoptics.com/p/bfs-u3-04s2m-c-usb-31-blackflyr-s-monochrome-camera/49867/
- ELP OV4689: https://www.desertcart.ae/products/491800223-elp-usbfhd08s-lc1100.md (reseller listing; verify with ELP)

**Recommendation:**

- Buy **two Arducam B0332** (one as the instrument, one spare or for stereo checks).
- Buy **one Raspberry Pi Global Shutter Camera** with a Pi 5 for hardware-triggered
  exposures. Its exposure timing is defined by an external pulse and documented.
- Add the Blackfly S only if the B0332 trigger proves undocumented or unusable.
- Use any rolling-shutter webcam as a "customer device" example.

## 5. Decoding the 16-bit word

### 5.1 One-time setup per camera position

1. Put the DUT in pattern mode (`POST /api/display {"mode":"blank"}`, then
   `walk`) through the HTTP API. Capture:
   - a **dark frame**: all off (`PATTERN = 0x0000`);
   - a **flat frame**: all on (`PATTERN = 0xFFFF`). This is brief, because of the
     current budget: about 0.21–0.31 A at full brightness;
   - 16 **walking-one frames**.
2. Locate the 64 LED blobs: threshold (walking-one minus dark), take connected
   components, and use the centroid plus a circular ROI of 0.8 × the window
   radius. Label each blob (row r, bit k) from the known walking order, and
   **verify that bit 15 is at the left**.
3. For each blob, compute the gain `g_rk = mean(flat) − mean(dark)` and the offset
   `o_rk = mean(dark)`. The normalised intensity is `I = (mean(ROI) − o)/g`. This
   removes LED bin spread, window transmission and lens vignetting.
4. **Linearity check:** repeat the flat frame at 5 brightness DAC codes and 3
   exposures. Fit the camera response. If it is not linear within 1 %, build a
   lookup table.
5. Record `y_r` (the mean image line of each row of blobs) for the rolling-shutter fit.

### 5.2 Per frame

1. Extract a 4 × 16 `I` matrix.
2. **Coarse word:** threshold bits with `|I − 0.5| > 0.3` from bit 15 downward,
   stopping at the first ambiguous bit. Require agreement across rows; rolling
   shutter allows only the expected `Δt`. Use the host clock or the DUT SSE time
   as a ±few ms prior when the top bits are ambiguous (e.g. at a 0x7FFF→0x8000 carry).
3. **Fine fit:** for each row, minimise `Σ_k w_k (I_rk − I_k(t_s,r; T_e))²` over
   `t_s,r` in a window around the coarse time. Use a grid search then refinement,
   as in §10. Weights `w_k = 1/σ²_rk` come from the per-blob noise measured on
   static frames.
4. **Global shutter:** fit a single `t_s` to all 64 values. **Rolling shutter:**
   fit `(t_0, t_line)` jointly across rows, or per row then a line fit.
5. **`T_e` handling:** treat `T_e` as a global nuisance parameter. Fit it on the
   first ~1000 frames, hold it fixed afterwards, and compare it with the camera's
   reported exposure. Some sensors have a fixed offset; the IMX296 adds 14.26 µs.
6. **Quality flags:** residual χ², saturation, a missing blob (occlusion), a row
   disagreement > 3σ, and an exposure overlapping the second boundary. The
   0xFFFF→0x0000 wrap is handled by working modulo 1 s.
7. Output per frame: `frame_id, host_rx_ns (CLOCK_REALTIME), v4l2_ts_ns, t_s
   (UTC s + frac), σ_t, t_line, T_e, χ², flags`.

---

## 6. Establishing camera frame timestamps against the reference

The word gives `t_s` in the **DUT's** time scale. To separate camera errors from
DUT errors, at least one path must tie the frame to the **reference** (TM3000A).
Four methods follow, from simplest to best. The plan uses 6.1 and 6.3, cross-checked
against the photodiode ground truth (§7).

### 6.1 Differential: reference word display in the same frame (recommended first)

Put a **second LED word display slaved to the reference** next to the DUT, in the
same field of view and on the same image lines (side by side, so a rolling
shutter samples both at the same `y`). Decode both in the same exposure:

```
offset_DUT = t_s(DUT word) − t_s(REF word)
```

Camera latency, exposure offset, `T_e` and `t_line` (for equal `y`) cancel.
What remains: decode noise, the difference in `δ_LED` between the two displays,
and the reference display's own offset to the reference PPS. That last term is
measured once with a photodiode and scope to ±50 ns.

There are two ways to get the reference display:

- **Golden unit (no new hardware).** A second beta calibrator whose gateware takes
  its PPS from **trigger-in J6** instead of GNSS, fed the TM3000A PPS through A1.
  It needs a gateware/firmware mode (`pps_source = ext`). This is a proposed
  feature request, not in ABI 1.0.
- **REF-WORD adapter (A3).** A small iCE40 board clocked by the reference 10 MHz
  and aligned to the reference PPS, driving 16 identical LEDs.

```mermaid
flowchart LR
    TM["TM3000A"] -->|"PPS, 10 MHz"| A1["A1 REF-DIST"]
    A1 -->|"PPS 5 V + 10 MHz"| REFW["Reference word display<br/>(golden unit or A3)"]
    DUT["DUT display (GNSS-disciplined)"] --- FOV(("same camera frame,<br/>same image lines"))
    REFW --- FOV
    FOV --> CAM["Camera (any shutter)"] --> PC["PC decoder"]
```

### 6.2 Hardware-triggered exposure (camera latency calibrated)

The camera is triggered by a pulse at a known UTC: the reference PPS through A2,
or DUT trigger-out scheduled at UTC second + d.

- The exposure starts at `t_trig + L_cam`. `L_cam` is the camera's trigger-to-
  exposure latency, which must be measured.
- For the IMX296, exposure equals the low-pulse width + 14.26 µs (verified,
  Raspberry Pi docs). The start-of-exposure latency is **not** documented, so measure it.

**Measuring L_cam (strobe scan):**

1. Use the REF-DIST/A2 reference LED. Flash it for 2 µs at `PPS + d`.
2. Trigger the camera at PPS. Sweep `d` from −50 µs to `T_e + 50 µs` in 1 µs steps,
   30 frames per step.
3. The flash appears only while `L_cam ≤ d ≤ L_cam + T_e`. Its two edges give
   `L_cam` and the true `T_e` to within about 1 µs.
4. Then decode the DUT word from triggered frames:
   `offset_DUT = t_s(decoded) − (t_trig + L_cam)`.

### 6.3 Exposure strobe timestamped by the DUT or the TICC (best absolute)

Machine-vision cameras such as the Blackfly S output an *ExposureActive* line.

- Feed it through A2, which handles level conversion and the open-collector
  pull-up, into **DUT trigger-in J6**, both edges (`trig_in_both_edges`), and/or
  into **TICC chB** against the reference PPS on chA.
- The DUT then timestamps the exposure start and end in GNSS time. The TICC does
  the same in reference time, to ~60 ps resolution.
- The strobe output delay (opto-isolated outputs can be µs) is measured once with
  the A2 reference LED flash scan (as in §6.2) or a photodiode.
- With the strobe, every frame carries an independent exposure timestamp:

```
offset_DUT = t_s(decoded) − t_strobe(TICC, reference)
```

### 6.4 Reference PPS LED in frame (minimum hardware)

Run a reference LED on the TM3000A PPS (50 % duty, on at the second) through A1
and place it in the frame.

- In frames whose exposure straddles the second, the LED intensity gives the
  fraction of the exposure after the edge: `t_edge = t_s + (1 − I_ref)·T_e`.
- There is only one PPS edge per second. The chance that some frame's exposure
  covers it is `T_e × fps`: at 120 fps and 100 µs that is 1.2 % per second, so
  roughly **one useful frame every ~80 s** at random phase (calculated). That is
  slow, but adequate for an hours-long holdover run or as a sanity check.
- To speed it up, lengthen `T_e` for the reference-LED crop only (not possible
  on one sensor). Better, use §6.2 or §6.3, or run the reference LED from a faster
  reference-derived square wave. A3 can output, for example, reference bit 6
  (976.6 µs half-period), which gives an edge in essentially every frame.
- The DUT's own **D74 PPS LED** can be used the same way, if a side mirror or an
  oblique view reaches the right-edge window. That measures the display against
  the DUT's GNSS PPS internally.

---

## 7. Camera-free ground truth (photodiode + scope/TICC)

Everything the camera measures about the DUT is first measured without a camera,
using:

- **Photodiode:** Thorlabs DET36A2 (Si, 350–1100 nm, 3.6 × 3.6 mm). The DET36A
  rise time is 14 ns max, at ~$112 per search snippet; check the current DET36A2
  price. Use it into 50 Ω on the scope. Or use the A2 photodiode comparator, so
  its output can feed the TICC.
- **Scope:** ch1 = reference PPS (A1), ch2 = photodiode, ch3 = DUT TP13 PPS_SRC.
  10 MHz reference in, if available.

### 7.1 Display offset vs UTC and column skew

- Hold the photodiode over LED (row r, bit k) using a 3D-printed collar on the
  case window.
- Trigger on the reference PPS rising edge. The **falling** optical edge near
  0 s is the 0xFFFF→0x0000 wrap.
- Define `δ_disp(r,k) = t_fall − t_PPS_ref`. This includes the PPS sync pipeline,
  FPGA output, buffer, MOSFET and LED turn-off.
- Repeat for all 16 columns of one row and all 4 rows of one column. That gives
  **column skew** and **row uniformity**.
- Also measure the **rising** edge of bit 0 at +15.2588 µs. The turn-on vs
  turn-off asymmetry is affected by the 47 pF speed-up capacitors.

Expected (assumption):

- `δ_disp` of a few hundred ns: 2–3 ticks of synchroniser at 12.5 or 100 ns, plus
  ~50–200 ns of driver/LED delay, plus the DUT PPS error vs the reference (±30 ns RMS).
- Column skew < 100 ns.

### 7.2 How it ties to the camera

`δ_LED` in the exposure model (§2.1) is the per-column optical delay relative to
the FPGA's notion of time. It comes from 7.1 minus the PPS term. With
`δ_LED ≤ 0.2 µs` and a camera precision of ~1 µs, it is a small correction, but
it is applied anyway.

---

## 8. Measurements

Every measurement session is wrapped in `POST /api/calibration/session` (start
and stop, with a label). It logs the firmware hash, FPGA `BUILD_ID`, ABI, the
brightness DAC code, the camera model and settings, the reference state
(TM3000A lock, antenna delay) and cable lengths.

> The DUT API names follow the firmware sketch: `/api/status`, `/api/time`,
> `/api/gps`, `/api/timemarks`, `/api/events`, `/api/trigger/out`,
> `/api/display`, `/api/calibration/session`, and an SSE stream. Request and
> response fields below are **assumptions** until the parallel firmware work
> publishes its schema.

### (a) DUT display-vs-UTC offset and uncertainty

| Step | Detail |
|---|---|
| Ground truth | §7.1: photodiode vs reference PPS on all 16 columns. Gives `δ_disp ± σ` |
| Camera, differential | §6.1. Run ≥ 10 min at 120 fps (≈ 72 000 frames). Report the median, MAD-σ, and Allan/TDEV of `offset_DUT(t)` |
| Camera, absolute | §6.3 strobe method (or §6.2 trigger). Same statistics |
| Consistency | The camera result must agree with the photodiode `δ_disp` within the combined uncertainty. **This validates the webcam method itself** |
| Acceptance (provisional) | Photodiode: \|δ_disp\| < 1 µs, column skew < 200 ns, stable over 1 h within ±100 ns. Camera differential: \|mean − δ_disp\| < 1 µs. Single-frame σ_t ≤ 2 µs at T_e = 100 µs |

### (b) End-to-end latency of an external device ("calibrate external devices")

This is the product use case: the calibrator is in front of a device and its
timestamps are compared with the decoded UTC.

**b1. Camera + host.** Point the device camera at the calibrator. For each frame
the host records:

- `t_host`: application receive time on CLOCK_REALTIME, which is PTP-disciplined
  to the reference on the analysis PC, or NTP-disciplined to the DUT on a
  customer machine;
- the driver timestamp, if any.

Decode `t_s` (start of exposure, or the start line for rolling shutter, with
`t_line`). Then:

- `latency = t_host − (t_s + T_e/2)` (mid-exposure convention; record which
  convention is used);
- `driver_offset = t_v4l2 − t_s`.

Report the distribution (min, median, p95, p99), the frame-interval jitter, the
dropped frames (gaps in decoded time), `t_line` and `T_e`. Repeat at each
resolution/fps mode used.

**b2. Sensor or actuator with a light or electrical stimulus.** Use DUT trigger-out
(`POST /api/trigger/out` at UTC second + offset, width, period) to drive the
stimulus: an LED flash via A2, a solenoid, or an audio click through an
amplifier. The device timestamps it on its own clock, so
`device_latency = t_device − t_out_UTC`. Trigger-out accuracy is established
in (d).

**b3. Another computer's clock.** The computer toggles a GPIO at its own clock's
`t = N + 0.5 s` (or simply logs the time it toggled). The edge enters DUT
trigger-in J6, through A1-style 5 V buffering if its GPIO is 3.3 V. The DUT
timestamps it in UTC, so `clock_offset = t_logged − t_DUT_event`, with the GPIO
software latency as a bias that the computer can characterise by loopback.
This works without any camera.

**b4. Sensor with only optical input** (e.g. a photodiode logger). Point it at a
single display column. Bit-k edges occur at known UTC times (§1), so the device's
timestamps of the edges give its offset directly.

The uncertainty reported to the user is `√(σ_decode² + σ_DUT_display² + σ_host_clock²)`
plus documented systematics. The DUT display term comes from (a).

### (c) Trigger-in timestamp accuracy vs reference PPS

```mermaid
flowchart LR
    TM["TM3000A PPS"] --> A1["A1: 5 V buffer, 33 Ω, matched outputs"]
    A1 -->|"OUT1, 1 m RG-58 (~5 ns)"| J6["DUT J6 trigger IN"]
    A1 -->|"OUT2"| TICC["TICC chA"]
    J6 -.->|"TP19 TRIG_CMP / TP20 TRIG_3V3 probes"| SC["Scope"]
    A1 -->|"OUT3"| SC
```

1. Enable trigger-in on rising edges only. The FIFO records type 2 (trigger
   rising) next to type 1 (DUT GNSS PPS).
2. Per second: `e_in = t_event(UTC from DUT) − nearest integer second`. The
   reference PPS **is** the integer second, so `e_in` is the total input-path
   delay plus the DUT time-scale error.
3. **Separate the terms.** The scope measures the reference PPS → TP19 (comparator
   output) → TP20 (3.3 V translator) delays. The shared-antenna test in
   `master-clock.md` measures DUT PPS minus reference PPS. Then
   `input_delay = e_in − (DUT_PPS − REF_PPS)`.
4. **Cross-check with TIM-TM2.** The same conditioned edge reaches MAX-M10S EXTINT,
   so `/api/timemarks` gives the receiver's timestamp of the reference PPS. Compare
   it with the FPGA value. Expect agreement within the M10S accuracy estimate (the
   TM2 accuracy field) plus the EXTINT-vs-FPGA path difference.
5. **Amplitude dependence (calculated, board README).** The RC (R8 1 kΩ / C75 1 nF,
   R9 100 kΩ) gives a nominal threshold latency of 0.696 µs for 0–5 V drive.
   For 0–3.3 V drive it is ≈1.43 µs, from `τ·ln(3.267/(3.267−2.5))`, with
   τ = 0.99 µs and the 0.990 divider. Threshold sensitivity is 0.40 µs/V for 5 V
   drive vs 1.29 µs/V for 3.3 V. **This is why A1 drives J6 at 5 V.** Measure
   3.3 V and 5 V drive anyway and record both calibration constants.
6. **Acceptance (provisional):**
   - The calibrated input delay is stable within ±50 ns RMS over 1 h.
   - FPGA and TM2 agree within 100 ns plus the TM2-reported accuracy.
   - No missed or duplicate events over 24 h (86 400 events; sequence numbers continuous).

### (d) Trigger-out accuracy

1. Schedule a 1 PPS train at UTC second + 0 (and +250 000 000 ns) with a 10 ms
   width: `POST /api/trigger/out {"start":"next","offset_ns":0,"width_ns":1e7,"period_ns":1e9}`.
2. Measure J7 into a **1 MΩ** input against the reference PPS on the scope/TICC.
   **J7 is 5 V AHCT through 33 Ω into high-Z. Never terminate it in 50 Ω:** that
   would draw ~60 mA, far beyond the SN74AHCT1G125 output rating (calculated).
3. `e_out = t_J7 − (UTC second + requested offset)`. Expected: a fixed latency
   (FPGA output, U10) of tens of ns, plus tick quantization (12.5 ns at 80 MHz or
   100 ns at 10 MHz), plus the DUT time-scale error.
4. **Loopback:** a short SMA cable from J7 to J6. Compare each type-4 (trigger-out
   start) record with the type-2 capture. The difference is the output + input
   path delay, with no external reference needed. This is the field self-test.
5. Check that a late schedule (start in the past) is rejected and that no pulse
   occurs across reset, OTA or watchdog expiry.
6. **Acceptance (provisional):** |mean e_out| < 200 ns after calibration, RMS < 50 ns,
   zero missed or extra pulses over 24 h.

### (e) NTP server accuracy vs the reference NTP/PTP server

```mermaid
flowchart LR
    TM["TM3000A"] -->|"PTP, direct GbE"| NIC["PC Intel I210 PHC"]
    NIC -->|"phc2sys"| SYS["PC system clock (UTC ± ~1 µs)"]
    SYS -->|"NTP client queries, 1-16 s"| AP["2.4 GHz AP, dedicated"]
    AP -.->|"Wi-Fi"| DUT["DUT NTP server (ESP32-S2)"]
    SYS -->|"NTP queries (LAN)"| TMN["TM3000A NTP"]
```

1. Use `ptp4l -i <i210> -s` plus `phc2sys -s <i210> -w`. Check that the PTP offset
   stays < 1 µs. The vendor figure is < 500 ns plus jitter (verified, TM3000 manual).
2. Query the DUT with chrony as a `noselect` source (`server <dut> iburst noselect
   minpoll 0 maxpoll 4`), or with the script in §10. Record the offset θ, delay δ,
   stratum, leap indicator, refid, root delay and root dispersion.
3. Query the TM3000A NTP in the same way, as a control.
4. Run for 24 h, plus 1 h with the ESP Wi-Fi power-save **off** (`WIFI_PS_NONE`)
   vs the default modem sleep. Expect the latter to add tens to hundreds of ms
   of delay (assumption).
5. The NTP error is bounded by `|θ| ≤ δ/2` for asymmetry. Report θ for the 10 %
   of samples with the lowest δ ("minimum-delay filter") separately.
6. **Acceptance (provisional):**
   - Median |θ| < 1 ms and p95 |θ| < 5 ms with power-save off.
   - Stratum 1, refid `GPS`, LI = 0 only while GNSS is valid. In holdover:
     stratum ≥ 2 or a growing root dispersion. With no valid time: LI = 3
     (unsynchronised) and stratum 16.
   - No responses with a valid stratum before first lock.

### (f) OCXO holdover drift

1. **Lock and soak:**
   - Run locked ≥ 24 h. The AOC97 aging spec applies after 30 days, and the first
     days drift more.
   - Log `PPS_PERIOD`, the firmware's frequency estimate, PHASE_INC/PHASE_ADJ
     activity and the I_MON current.
   - Log the DUT OCXO frequency vs the reference directly: TICC chB on DUT
     trigger-out, programmed as a free-running 1 Hz in tick space
     (`TRIG_OUT_PERIOD` = TICK_HZ), against reference PPS on chA.
2. **Enter holdover:** disconnect the DUT antenna at the splitter's DC-blocked port.
   Keep the reference locked. Confirm the status goes to `HOLDOVER` and stays
   there, and that the uncertainty grows.
3. Measure continuously:
   - **display offset**: photodiode on one column vs reference PPS (TICC chB via
     the A2 comparator), or the camera differential method at 1 frame per 10 s;
   - **trigger-out offset** vs reference PPS (TICC);
   - **reference PPS on J6 as seen by the DUT**: the DUT's own estimate of its
     error, which is directly the holdover time error.
4. Durations: 1 h, 4 h and 24 h, at a stable 23 ± 1 °C. Repeat 1 h in the warm box
   (test plan §8).
5. Model: `x(t) = x0 + y0·t + ½·a·t²`. Report `y0` (fractional frequency at loss),
   `a` (aging/drift), and TDEV/MTIE. At constant temperature a residual of
   1 ppb gives 3.6 µs/h, i.e. about 0.24 LSB/h (calculated).
6. **Finding to verify (calculated from the ABI):** `PHASE_INC = round(2^48 / ticks_per_second)`.
   At 80 MHz ticks the increment is ≈ 3 518 437, so rounding alone can leave a
   rate error up to 0.5/3.5×10⁶ ≈ **1.4×10⁻⁷ (142 ppb)**. At 10 MHz ticks the
   figure is 1.8×10⁻⁸.
   - While locked, `pps_align` resets the phase every second, so the error is at
     most ~142 ns at the end of each second, which is harmless.
   - **In holdover it would accumulate to ~0.5 ms/hour (≈ 33 LSB/h)**, unless the
     firmware dithers PHASE_ADJ (0.23 ns granularity) from its fine frequency
     estimate, or the gateware widens the accumulator.
   - Test explicitly: holdover with firmware PHASE_ADJ disciplining off, then on.
7. **Acceptance (provisional):**
   - At 23 ± 1 °C after a 24 h soak: display and trigger-out error < 15 µs
     (1 LSB) after 1 h of holdover, and < 100 µs after 24 h.
   - Correct HOLDOVER flags throughout, and an honest uncertainty
     (reported ≥ measured).
   - Per `timing-and-displays.md` the initial policy **blanks** the calibrated
     display in holdover. This test needs a firmware test mode that keeps the
     display running and labels it HOLDOVER.

---

## 9. Lighting, optics and mounting

- **Dark or dim room.** Ambient light adds offset (removed by the dark frame) and
  shot noise. Avoid flicker sources (mains LEDs, fluorescent lights) or measure
  them in the dark frame. Turn the OLED off.
- Use **no flash or IR illumination** on the display. The B0332 has no IR filter,
  so block IR (or use a green bandpass filter, ~530 nm) if there are IR sources.
- Mount the DUT on its 1/4-20 tripod insert, square to the camera axis. Use a rigid
  camera mount at 0.3–0.6 m. Size the field of view so the 90 × 36 mm display
  (plus the reference display for §6.1) fills ≥ 60 % of the frame width.
- Use an **M12 lens** of a focal length chosen for the field of view. The B0332's
  70° lens at 0.3 m covers ~420 mm horizontally, which gives ~3 px/mm at 1280 px.
  A 6–8 mm M12 lens gives ~10 px/mm (calculated; check).
- **Brightness.** Start at DAC code 0 (full brightness) with a 100 µs exposure and
  adjust the gain. If saturated, lower LED_VDD instead of lengthening the exposure.
  Recalibrate the flat frame after any brightness change.
- Rolling-shutter cameras: keep the display rows horizontal in the image (§2.2).

## 10. Software sketch (Python, OpenCV + NumPy + requests)

The decode core below (`bit_high_time`, `model`, `fit_t0`) was run against
synthetic frames to produce the table in §2.1. The capture and API glue is a
sketch: the endpoint fields are assumptions until the firmware schema exists.

```python
#!/usr/bin/env python3
"""ledword.py - capture, decode and analyse the GPS calibrator LED word.

usage:
  ledword.py setup   --cam 0 --dut http://calib.local   # locate blobs, gains
  ledword.py capture --cam 0 --dut http://calib.local --seconds 600 --out run.npz
  ledword.py analyse run.npz
"""
import argparse, json, time
import numpy as np
import cv2
import requests

LSB = 1.0 / 65536.0
K = np.arange(16)

# ---------------------------------------------------------------- exposure model
def bit_high_time(t, k):
    """∫_0^t b_k; bit k is high in the 2nd half of each 2^(k+1)-LSB period."""
    P = (2.0 ** (k + 1)) * LSB
    n = np.floor(t / P)
    return n * P / 2 + np.maximum(0.0, t - n * P - P / 2)

def model(t0, te, led_delay=0.0):
    """Normalised intensity of the 16 bits for exposure [t0, t0+te)."""
    a = np.atleast_1d(t0)[:, None] - led_delay
    return (bit_high_time(a + te, K) - bit_high_time(a, K)) / te

def fit_t0(I, te, t_guess, half_window=4e-3, w=None, n=8001):
    """Grid + local refinement least squares; returns (t0, cost)."""
    w = np.ones(16) if w is None else w
    grid = t_guess + np.linspace(-half_window, half_window, n)
    cost = (((model(grid, te) - I) ** 2) * w).sum(1)
    i = int(np.argmin(cost)); step = grid[1] - grid[0]
    fine = grid[i] + np.linspace(-2 * step, 2 * step, 801)
    c2 = (((model(fine, te) - I) ** 2) * w).sum(1)
    j = int(np.argmin(c2))
    return float(fine[j]), float(c2[j])

def coarse_time(I, thresh=0.3):
    """Top-down threshold decode; returns (fraction_of_second, n_bits_decided)."""
    word, n = 0, 0
    for k in range(15, -1, -1):
        if abs(I[k] - 0.5) < thresh:
            break
        word |= int(I[k] > 0.5) << k
        n += 1
    return word * LSB, n

# ---------------------------------------------------------------- DUT API
class Dut:
    def __init__(self, base): self.base = base.rstrip("/")
    def get(self, path, **kw): return requests.get(self.base + path, params=kw, timeout=2).json()
    def post(self, path, body): return requests.post(self.base + path, json=body, timeout=2).json()
    def pattern(self, word): return self.post("/api/display", {"mode": "pattern", "pattern": word})
    def time_mode(self): return self.post("/api/display", {"mode": "time"})
    def session(self, action, **meta): return self.post("/api/calibration/session", {"action": action, **meta})

# ---------------------------------------------------------------- camera
def open_cam(idx, w=1280, h=800, fps=120, exposure_100us=1, gain=None):
    cap = cv2.VideoCapture(idx, cv2.CAP_V4L2)
    cap.set(cv2.CAP_PROP_FOURCC, cv2.VideoWriter_fourcc(*"MJPG"))
    cap.set(cv2.CAP_PROP_FRAME_WIDTH, w); cap.set(cv2.CAP_PROP_FRAME_HEIGHT, h)
    cap.set(cv2.CAP_PROP_FPS, fps)
    cap.set(cv2.CAP_PROP_AUTO_EXPOSURE, 1)          # V4L2 manual mode
    cap.set(cv2.CAP_PROP_EXPOSURE, exposure_100us)  # V4L2 units: 100 µs
    if gain is not None: cap.set(cv2.CAP_PROP_GAIN, gain)
    return cap

def grab(cap):
    ok, frame = cap.read()
    t_host = time.time_ns()                          # CLOCK_REALTIME (PTP-disciplined)
    if not ok: return None, t_host
    g = frame[:, :, 1] if frame.ndim == 3 else frame  # green channel / mono
    return g.astype(np.float32), t_host

def mean_frames(cap, n=30):
    return np.mean([grab(cap)[0] for _ in range(n)], axis=0)

# ---------------------------------------------------------------- setup
def setup(cap, dut):
    dut.pattern(0x0000); time.sleep(0.3); dark = mean_frames(cap)
    dut.pattern(0xFFFF); time.sleep(0.3); flat = mean_frames(cap)
    blobs = {}
    for k in range(16):
        dut.pattern(1 << k); time.sleep(0.3)
        img = mean_frames(cap, 10) - dark
        mask = (img > 0.5 * img.max()).astype(np.uint8)
        n, lab, stats, cent = cv2.connectedComponentsWithStats(mask)
        comps = sorted(range(1, n), key=lambda i: -stats[i, cv2.CC_STAT_AREA])[:4]
        if len(comps) != 4: raise RuntimeError(f"bit {k}: found {len(comps)} blobs")
        comps.sort(key=lambda i: cent[i][1])            # rows top->bottom
        for r, i in enumerate(comps):
            rad = 0.4 * np.sqrt(stats[i, cv2.CC_STAT_AREA] / np.pi) * 2
            blobs[(r, k)] = (float(cent[i][0]), float(cent[i][1]), float(rad))
    xs15 = np.mean([blobs[(r, 15)][0] for r in range(4)])
    xs0 = np.mean([blobs[(r, 0)][0] for r in range(4)])
    assert xs15 < xs0, "bit 15 must be on the left: check camera mirroring"
    dut.time_mode()
    return {"dark": dark, "flat": flat, "blobs": blobs}

def roi_means(img, blobs):
    h, w = img.shape
    yy, xx = np.mgrid[0:h, 0:w]
    out = np.zeros((4, 16))
    for (r, k), (cx, cy, rad) in blobs.items():
        x0, x1 = int(cx - rad), int(cx + rad) + 1
        y0, y1 = int(cy - rad), int(cy + rad) + 1
        sub = img[y0:y1, x0:x1]
        m = (xx[y0:y1, x0:x1] - cx) ** 2 + (yy[y0:y1, x0:x1] - cy) ** 2 <= rad ** 2
        out[r, k] = sub[m].mean()
    return out

# ---------------------------------------------------------------- decode one frame
def decode(img, cal, te, t_prior):
    raw = roi_means(img, cal["blobs"])
    dark = roi_means(cal["dark"], cal["blobs"]); flat = roi_means(cal["flat"], cal["blobs"])
    I = (raw - dark) / np.maximum(flat - dark, 1e-6)
    rows = []
    for r in range(4):
        tc, nbits = coarse_time(I[r])
        if nbits >= 10:                                   # clean top bits: narrow search
            t, c = fit_t0(I[r], te, tc, half_window=max(2 * te, 2e-3))
        else:                                             # carry/ambiguous: wide search around prior
            t, c = fit_t0(I[r], te, t_prior % 1.0, half_window=0.05, n=40001)
        y = np.mean([cal["blobs"][(r, k)][1] for k in range(16)])
        rows.append((y, t, c))
    y, t, c = map(np.array, zip(*rows))
    t = np.unwrap(t * 2 * np.pi) / (2 * np.pi)         # handle 0xFFFF->0 wrap
    slope, icpt = np.polyfit(y, t, 1)                   # rolling shutter line time
    return {"t_rows": t, "t_line": slope, "t0": icpt, "cost": c, "sat": bool((raw > 250).any())}

# ---------------------------------------------------------------- capture loop
def capture(args):
    dut = Dut(args.dut); cap = open_cam(args.cam, exposure_100us=args.exp)
    cal = setup(cap, dut)
    te = args.exp * 100e-6
    dut.session("start", label=args.label, camera=args.cam, te=te)
    recs = []
    t_prev, dt_frame = None, 1.0 / 120
    t_end = time.time() + args.seconds
    while time.time() < t_end:
        img, t_host = grab(cap)
        if img is None: continue
        # prior: previous decoded exposure + one frame, else host time minus a guessed 50 ms latency
        prior = (t_prev + dt_frame) if t_prev is not None else (t_host * 1e-9 - 0.05)
        d = decode(img, cal, te, t_prior=prior)
        t_prev = d["t0"]
        sec = np.floor(t_host * 1e-9 - d["t0"] + 0.5)   # integer second from host clock
        recs.append((t_host, cap.get(cv2.CAP_PROP_POS_MSEC), sec + d["t0"], d["t_line"],
                     *d["t_rows"], *d["cost"], d["sat"]))
    dut.session("stop")
    np.savez(args.out, recs=np.array(recs, dtype=float), meta=json.dumps(vars(args)))

# ---------------------------------------------------------------- statistics
def analyse(path):
    rec = np.load(path)["recs"]
    t_host = rec[:, 0] * 1e-9; t_exp = rec[:, 2]
    lat = (t_host - t_exp) * 1e3
    ok = rec[:, -1] == 0
    print(f"frames {len(rec)}  usable {ok.sum()}")
    print(f"host latency ms: median {np.median(lat[ok]):.3f}  p95 {np.percentile(lat[ok],95):.3f}"
          f"  p99 {np.percentile(lat[ok],99):.3f}")
    dt = np.diff(t_exp[ok]); print(f"frame interval µs: mean {dt.mean()*1e6:.1f} sd {dt.std()*1e6:.2f}")
    print(f"line time µs: {np.median(rec[ok,3])*1e6:.3f}")
    rows = rec[ok, 4:8]; spread = (rows - rows.mean(1, keepdims=True)) * 1e6
    print(f"row disagreement (after line-time fit) µs RMS: {spread.std():.2f}")

def ntp_probe(host, n=100):
    """Minimal SNTP client for test (e): offset θ and delay δ vs local (PTP-disciplined) clock."""
    import socket, struct
    EPOCH = 2208988800
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(1)
    out = []
    for _ in range(n):
        pkt = bytearray(48); pkt[0] = 0x23                 # LI=0 VN=4 Mode=3
        t1 = time.time_ns(); s.sendto(pkt, (host, 123))
        data, _ = s.recvfrom(48); t4 = time.time_ns()
        li_vn_mode, stratum = data[0], data[1]
        def ts(o): sec, frac = struct.unpack("!II", data[o:o + 8]); return (sec - EPOCH) * 1e9 + frac * 1e9 / 2**32
        t2, t3 = ts(32), ts(40)
        theta = ((t2 - t1) + (t3 - t4)) / 2; delta = (t4 - t1) - (t3 - t2)
        out.append((t1, theta, delta, stratum, li_vn_mode >> 6, data[12:16]))
        time.sleep(1)
    return out

if __name__ == "__main__":
    ap = argparse.ArgumentParser(); ap.add_argument("cmd")
    ap.add_argument("path", nargs="?"); ap.add_argument("--cam", type=int, default=0)
    ap.add_argument("--dut", default="http://calib.local"); ap.add_argument("--exp", type=int, default=1)
    ap.add_argument("--seconds", type=float, default=60); ap.add_argument("--out", default="run.npz")
    ap.add_argument("--label", default="bench")
    a = ap.parse_args()
    if a.cmd == "capture": capture(a)
    elif a.cmd == "analyse": analyse(a.path)
    elif a.cmd == "setup":
        cap = open_cam(a.cam, exposure_100us=a.exp); print(len(setup(cap, Dut(a.dut))["blobs"]), "blobs")
```

Notes on the sketch:

- `cv2.VideoCapture.read()` returns the *next* frame, not the newest. Host
  timestamps then include queueing. For latency work use V4L2 directly
  (`v4l2-ctl --stream-mmap --stream-to` or `pyv4l2`) and read the buffer
  timestamp and flags. Linux uvcvideo reports CLOCK_MONOTONIC timestamps; check
  the `V4L2_BUF_FLAG_TSTAMP_SRC_*` flag to see whether they are start-of-exposure
  or end-of-frame. Map CLOCK_MONOTONIC to CLOCK_REALTIME by sampling both
  around each frame.
- Record raw ROI means (4 × 16 per frame) as well as the fitted times, so the
  model can be refitted offline with an improved `T_e`, `δ_LED` or nonlinearity.
- For production, port the fitter to Rust. The closed-form model is branch-free
  and vectorises well.

## 11. Error budget

### 11.1 DUT display offset vs UTC

| Term | Photodiode (§7.1) | Camera differential (§6.1) | Camera absolute (§6.3 strobe) | Basis |
|---|---|---|---|---|
| Reference PPS vs UTC | ±20 ns | ±20 ns (via the reference display) | ±20 ns | TM3000 manual §8.4 (verified) |
| Reference cables/distribution (A1 skew, coax 5 ns/m) | ±5 ns after calibration | ±5 ns | ±5 ns | calculated / to measure |
| Scope/TICC timing | ±1 ns / <60 ps | – | <60 ps (TICC) | TAPR (verified) |
| Photodiode + amplifier delay | ±10 ns (DET36A ≤14 ns rise) | ±10 ns (reference display calibration) | – | Thorlabs (verified rise time) |
| Reference display offset (A3/golden) | – | ±50 ns | – | to measure |
| `δ_LED` column skew | measured directly | ±100 ns (assumption, corrected) | ±100 ns | to measure |
| Decode noise per frame (T_e = 100 µs, σ_I = 2 %) | – | 1.2 µs/row → ~0.6 µs for 4 rows | ~0.6 µs | simulated (§2.1) |
| Decode noise, mean of N = 10⁴ frames | – | ~6 ns | ~6 ns | √N, assuming no systematics |
| Exposure model error (non-boxcar shutter, sensor offset) | – | cancels | ±0.5–2 µs unless calibrated by flash scan | assumption |
| Strobe output delay | – | – | ±100 ns after flash-scan calibration (opto outputs may be µs before calibration) | assumption |
| Camera nonlinearity / MJPEG | – | ±0.2 µs (residual after LUT) | ±0.2 µs | assumption |
| **Total (1σ, systematic-dominated)** | **≈ 30 ns** | **≈ 0.25 µs for the mean, 0.6 µs single frame** | **≈ 0.5–2 µs** | RSS |

### 11.2 External camera latency (b1), typical USB webcam

| Term | Size | Note |
|---|---|---|
| DUT display offset | < 0.3 µs | from (a) |
| Decode (rolling shutter, 1 ms exposure) | ~8–20 µs per frame | §2.1 table; long exposures are common on webcams |
| `t_line` model | < 1 µs | fitted |
| Host clock vs UTC | ~1 µs (PTP + I210) / 0.1–1 ms (NTP over LAN) / 1–5 ms (DUT NTP over Wi-Fi) | (e) |
| Host timestamp position (app vs driver) | 0.1–10 ms | dominant, and it is what is being measured |
| **Result** | Latency distributions to **≲ 0.1 ms** | Much smaller than typical UVC latency of 30–150 ms (assumption) |

### 11.3 Trigger in/out and holdover

| Quantity | Dominant terms | Expected total |
|---|---|---|
| Trigger-in (c) | input RC + comparator threshold (±50 mV × 0.40 µs/V ≈ ±20 ns), tick quantization (12.5 ns/√12 ≈ 3.6 ns RMS at 80 MHz; 29 ns at 10 MHz), DUT PPS ±30 ns RMS | ≈ 40 ns RMS after constant-delay calibration |
| Trigger-out (d) | tick quantization, AHCT + 33 Ω into the cable, DUT PPS | ≈ 35 ns RMS |
| Holdover (f), 1 h at 23 ± 1 °C | frequency estimate at loss (<10⁻¹⁰ after 1000 s averaging, calculated: 30 ns × √(12/N³)), OCXO temperature/aging (≤ 1 ppb assumed in a stable lab), **PHASE_INC quantization up to 142 ppb unless corrected** | 0.4–4 µs if corrected; **up to ~510 µs if not** |
