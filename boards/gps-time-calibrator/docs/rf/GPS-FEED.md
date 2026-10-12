# GPS antenna feed / stackup calculation

## Current design: two-layer 1.6 mm (2026-10-12)

The carrier moves to a nominal **1.6 mm two-layer FR4** build (JLCPCB standard
construction, 1 oz copper) for JLCPCB Economic PCBA eligibility. JLCPCB does not
offer controlled impedance on two-layer boards, so this is a nominal design
value, not a fabricator-controlled impedance.

Assumed cross-section: ~1.53 mm FR4 between F.Cu and B.Cu, Er 4.5, 35 um copper,
soldermask 1.2 mil over substrate / 0.6 mil over trace, mask Er 3.8 (JLCPCB's
published mask parameters).

**Feed geometry:** GNSS_RF on F.Cu from U6.11 (188.25, 90.00) to J5.1
(197.46, 90.00), 9.21 mm, **0.90 mm wide**, **0.20 mm** clearance to the F.Cu GND
pour (rule in `calibrator.kicad_dru`; refilled pour measured 0.205 mm from the
trace edge). Six 0.5/0.25 mm GND vias at y = 88.95 and 91.05 (1.05 mm from the
centreline), x = 189.75, 193.0 and 194.6 mm, tie the coplanar grounds to B.Cu;
L1 and the bias network occupy x 190.3-192.7. L1 (27 nH bias choke) sits with
its 1.02 mm RF pad centred on the feed (y 89.49-90.51 vs trace 89.55-90.45), so
it overhangs the line by only ~0.06 mm per side instead of a 0.55 mm one-sided
bulge into the gap. B.Cu under the feed is solid GND pour only.

Model: JLCPCB **CoatedCoplanarWaveguideWithLowerGnd1B**, geometry only (no board
upload). The same session reproduced the four-layer case below (50.50 ohm).

| Width | 0.15 mm gap | 0.20 mm gap | 0.25 mm gap |
|---|---:|---:|---:|
| 0.26 mm (old) | 62.8 | 69.8 | 75.4 |
| 0.60 mm | 50.8 | 56.0 | 60.2 |
| 0.90 mm | 45.7 | **49.9** | 53.4 |
| 1.10 mm | 43.2 | 47.0 | 50.2 |

0.90 mm / 0.20 mm was chosen: it is close to U6's 0.8 mm RF pad and L1's ~1.0 mm
pad, a smaller step to J5's 1.5 mm land, and less etch-sensitive than a 0.15 mm
gap. Sensitivity (closed-form metal-backed CPW, offset-corrected to the JLCPCB
results; the closed form reads 3-6 ohm low in absolute terms):

| Variation | Z (ohm) |
|---|---:|
| nominal | ~50 |
| dielectric 1.45 / 1.60 mm | 50.1 / 50.4 |
| Er 4.2 / 4.8 | 51.6 / 49.1 |
| gap -0.03 / +0.03 mm | 46.9 / 53.0 |
| width -0.05 mm | 51.1 |

Ground spacing to B.Cu barely matters; etched gap width dominates. The line is
under 0.1 wavelength at 1575 MHz, so a few ohms of error has limited effect on
the antenna match. `gps-feed-jlc-2layer.json` holds the submitted inputs and
returned results; reproduce with
`tools/hardware/calibrator_gps_impedance_2layer.py`.

**Conversion status:** the PCB file still carries the former four-layer stackup
with In1 GND and In2 VIN_5V planes. GND is fully carried by the F.Cu/B.Cu pours,
but VIN_5V still depends on In2 (a trial removal leaves 151 unconnected VIN_5V
items). The KiCad stackup and layer count change once VIN_5V is routed on the
outer layers.

## Superseded: four-layer JLC04161H-7628 design (2026-09-26)

Calculated 2026-09-26 for the GPS calibrator carrier, not the 1.0 mm daughterboard.

### Fabrication stackup

Order **nominal 1.6 mm, four-layer JLC04161H-7628**, 1 oz outer / 0.5 oz inner
copper. The selected stackup is recorded in `.kicad-pcb.json` and the PCB file.
The SMA edge-launch connector is also selected for a nominal 1.6 mm board.

| Layer | Thickness (mm) | Relative permittivity |
|---|---:|---:|
| F.Cu | 0.035 | — |
| 7628 prepreg | 0.2104 | 4.4 |
| In1.Cu (GND reference) | 0.0152 | — |
| FR4 core | 1.065 | 4.6 |
| In2.Cu | 0.0152 | — |
| 7628 prepreg | 0.2104 | 4.4 |
| B.Cu | 0.035 | — |

Copper plus dielectric sum is 1.5862 mm, consistent with nominal 1.6 mm;
mask thickness is not the reference-plane spacing. Do not substitute an arbitrary
four-layer stackup with a different outer prepreg.
Source: [JLCPCB stackups and material parameters](https://jlcpcb.com/impedance).

### Geometry and calculated result

The straight GNSS_RF feed is on F.Cu from U6.11 (188.25,90.00) to J5.1
(197.46,90.00), length **9.21 mm**, width **0.26 mm**. The bias branch joins at
(192.25,90.00). Its 1.91 mm branch terminates at L1's RF pad.

Model: JLCPCB **CoatedCoplanarWaveguideWithLowerGnd1B** (grounded coplanar,
coated), using the [manufacturer calculator](https://jlcpcb.com/pcb-impedance-calculator).
Only numeric cross-section geometry was sent; no board files were uploaded.
Inputs (API uses mil):

- H1 = 0.2104 mm (8.283465 mil), Er1 = 4.4.
- Trace base W1 = 0.26 mm; top W2 = 0.2473 mm (0.5 mil etch taper).
- Coplanar gap D1 = 0.15 mm, ground width G1 = 0.508 mm (20 mil).
- T1 = 0.035 mm nominal copper; a second case uses 0.04064 mm (1.6 mil)
  to show sensitivity to finished/plated copper thickness.
- Mask C1 = 0.03048 mm (1.2 mil) above substrate and C2 = 0.01524 mm
  (0.6 mil) above trace, mask Er = 3.8, per JLCPCB's published parameters.

| Copper | Coplanar gap | Calculated impedance |
|---|---|---:|
| 35 um | 0.15 mm (design) | **50.50 ohm** |
| 40.64 um | 0.15 mm (sensitivity) | **49.84 ohm** |
| 35 um | 0.20 mm (gap sensitivity) | 53.21 ohm |
| 40.64 um | 0.20 mm (gap sensitivity) | 52.62 ohm |

`gps-feed-jlc.json` contains the complete submitted inputs and returned results.
Reproduce with `tools/hardware/calibrator_gps_impedance.py` (requires
websocket-client and network access). The 35 um design case gives effective
permittivity 3.1411 and approximately 5.912 ps/mm propagation delay, or 54.45 ps
for the 9.21 mm uniform line approximation.

### Physical scope and limits

The custom rule sets GNSS_RF-to-GND-zone clearance to 0.15 mm. Filled copper
sampling at x190,191,193,194 mm finds ground about 0.155 mm from the trace edge
(5 um sampling resolution). In1 GND is present beneath those points. At the
receiver pad, bias tee and wide SMA signal land the geometry deliberately departs
from a uniform transmission line; the calculator does not model their reflections,
connector launch, solder, finite ground shape, via inductance or antenna performance.
The return-plane sampling report is `gps-feed-geometry.json`.

Request a 50-ohm controlled-impedance outer-layer feed using this exact stackup
and have the fabricator confirm finished copper/mask/etch geometry before release.
These are nominal cross-section calculations, not VNA measurements or an RF
sign-off. Carrier routing is complete; native electrical checks are clean. Hardware RF validation remains outstanding.

### Independent-tool discrepancy

The managed kct CPWG calculation returned 77.77 ohm for nominal width/gap.
It is preserved in `gps-feed-kct.json` for reproducibility but **not used as the
manufacturing target**: inspection of its implementation shows a sinh substrate
mapping, unlike the tanh metal-backed mapping in the documented
[scikit-rf grounded CPW implementation](https://scikit-rf.readthedocs.io/en/latest/_modules/skrf/media/cpw.html),
and it omits this soldermask/etch cross-section. The JLCPCB coated grounded model
above is the applicable calculation here.
