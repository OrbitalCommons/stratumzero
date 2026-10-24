#!/usr/bin/env python3
"""OCXO power-on edge: switched current, FPGA ocxo_ok and device-side gateway pings,
all on the device clock, relative to the OCXO_EN edge (t = 0).

Inputs (this directory): summary.json, samples.csv, pings.csv from
GET /api/diag/ocxo_poweron[/samples|/pings/<n>]. Writes poweron.svg/png (full run)
and poweron-edge.svg/png (zoom on the first seconds), and prints loss per window.
"""
import csv, json, pathlib
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

D = pathlib.Path(__file__).parent
BG, FG, MUTED = "#1a1b26", "#c0caf5", "#565f89"
BLUE, GREEN, RED, ORANGE, PURPLE = "#7aa2f7", "#9ece6a", "#f7768e", "#e0af68", "#bb9af7"

summ = json.load(open(D / "summary.json"))
S = [(int(r["t_ms"]) / 1e3, int(r["current_ma"]) if r["current_ma"] else None, r["ocxo_ok"] == "1") for r in csv.DictReader(open(D / "samples.csv")) if r["t_ms"]]
P = [(int(r["t_ms"]) / 1e3, int(r["rtt_ms"]) if r["rtt_ms"] else None) for r in csv.DictReader(open(D / "pings.csv")) if r["t_ms"]]
T = summ["first_ocxo_ok_ms"] / 1e3 if summ["first_ocxo_ok_ms"] is not None else None


def loss(a, b):
    sel = [r for t, r in P if a <= t < b]
    return len(sel), sum(1 for r in sel if r is None)


def draw(xlim, name, title):
    fig, (ax1, ax2, ax3) = plt.subplots(3, 1, figsize=(11, 8), sharex=True, facecolor=BG, gridspec_kw={"height_ratios": [2.2, 0.6, 2]})
    for ax in (ax1, ax2, ax3):
        ax.set_facecolor(BG)
        ax.tick_params(colors=FG)
        for s in ax.spines.values():
            s.set_color(MUTED)
        ax.grid(color=MUTED, alpha=0.35, linewidth=0.6)
        ax.axvline(0, color=ORANGE, linewidth=1.2)
        if T is not None:
            ax.axvline(T, color=PURPLE, linewidth=1.2, linestyle="--")
        ax.set_xlim(*xlim)
    ts = [t for t, ma, _ in S if ma is not None]
    ax1.plot(ts, [ma for _, ma, _ in S if ma is not None], color=BLUE, linewidth=1.2, marker=".", markersize=2.5)
    ax1.set_ylabel("switched current (mA)", color=FG)
    ax1.set_title(title, color=FG, fontsize=11)
    ax1.text(0, 1.02, " OCXO_EN", transform=ax1.get_xaxis_transform(), color=ORANGE, fontsize=8)
    if T is not None:
        ax1.text(T, 1.02, f" 10 MHz seen (T = {T*1e3:.0f} ms)", transform=ax1.get_xaxis_transform(), color=PURPLE, fontsize=8)
    ax2.step([t for t, _, _ in S], [1 if ok else 0 for _, _, ok in S], where="post", color=GREEN)
    ax2.set_yticks([0, 1], ["no", "yes"])
    ax2.set_ylabel("ocxo_ok", color=FG)
    ok = [(t, r) for t, r in P if r is not None]
    lost = [t for t, r in P if r is None]
    ax3.scatter([t for t, _ in ok], [max(r, 1) for _, r in ok], s=6, color=BLUE, label="gateway ping RTT (device-side)")
    ax3.scatter(lost, [400] * len(lost), s=14, marker="|", color=RED, label="timeout (200 ms)")
    ax3.set_yscale("log")
    ax3.set_ylim(0.8, 600)
    ax3.set_ylabel("RTT (ms, log)", color=FG)
    ax3.set_xlabel("time from OCXO_EN (s)", color=FG)
    ax3.legend(loc="upper left", facecolor=BG, edgecolor=MUTED, labelcolor=FG, fontsize=8)
    fig.tight_layout()
    fig.savefig(D / f"{name}.svg", facecolor=BG)
    fig.savefig(D / f"{name}.png", facecolor=BG, dpi=110)


end = max([t for t, *_ in S] + [t for t, _ in P])
draw((min(t for t, _ in P) - 0.2, end), "poweron", "OCXO power-on: current, 10 MHz detection and Wi-Fi (device clock)")
edge_hi = max(3.0, (T or 0) * 2.5) if T is None or T < 4 else T + 3
draw((-2, min(end, edge_hi)), "poweron-edge", "OCXO power-on edge (zoom)")

print(json.dumps(summ))
print(f"T (first ocxo_ok) = {T} s")
windows = [(-4, 0, "before edge (OCXO off)")]
if T is not None and T > 0.04:
    windows.append((0, T, "edge -> T (powered, no 10 MHz yet)"))
    windows.append((T, T + 2, "T -> T+2 s (10 MHz running)"))
    windows.append((T + 2, end, "rest of run"))
else:
    windows += [(0, 2, "0-2 s"), (2, end, "rest of run")]
for a, b, label in windows:
    n, l = loss(a, b)
    print(f"{label:<40} {n:5d} pings  {l:5d} lost  {100*l/max(1,n):5.1f} %")
peak = max((ma for _, ma, _ in S if ma is not None), default=None)
last = [ma for t, ma, _ in S if ma is not None and t > end - 5]
print(f"current: peak {peak} mA, last 5 s mean {sum(last)/max(1,len(last)):.0f} mA")
