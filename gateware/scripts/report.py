#!/usr/bin/env python3
"""Summarise a nextpnr-ice40 --report JSON: per-clock Fmax and utilisation."""
import json
import sys

rep = json.load(open(sys.argv[1]))
print("Clock domains (nextpnr):")
for clk, d in sorted(rep.get("fmax", {}).items()):
    ach, con = d.get("achieved", 0.0), d.get("constraint", 0.0)
    status = "PASS" if ach >= con else "FAIL"
    print(f"  {clk:32s} Fmax {ach:7.2f} MHz  (constraint {con:6.2f} MHz)  {status}")
print("Utilisation:")
for bel in ("ICESTORM_LC", "ICESTORM_RAM", "ICESTORM_SPRAM", "SB_IO", "SB_GB",
            "ICESTORM_PLL", "ICESTORM_HFOSC", "ICESTORM_DSP"):
    u = rep.get("utilization", {}).get(bel)
    if u:
        print(f"  {bel:16s} {u['used']:5d} / {u['available']:5d}  "
              f"({100.0 * u['used'] / u['available']:.0f}%)")
if len(sys.argv) > 2:
    luts = ffs = carry = 0
    text = open(sys.argv[2]).read()
    text = text[text.rfind("Printing statistics"):]
    text = text[:text.find("=== design hierarchy ===")]
    for line in text.splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[0].isdigit():
            n, cell = int(parts[0]), parts[1]
            if cell == "SB_LUT4":
                luts = n
            elif cell.startswith("SB_DFF"):
                ffs += n
            elif cell == "SB_CARRY":
                carry = n
    if luts:
        print(f"Yosys cells: {luts} SB_LUT4, {ffs} flip-flops, {carry} SB_CARRY")
