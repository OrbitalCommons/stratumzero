#!/usr/bin/env python3
"""Plot the OCXO on/off Wi-Fi experiment.

Inputs (this directory): ping.csv from pinglog.py, cycle_start.json (when the
device accepted the cycle; Mac clock), device_report.json (GET
/api/diag/ocxo_cycle). The device schedule is in its own uptime, mapped to the Mac
clock at the moment the start command was accepted (error is one HTTP round trip).
Writes ocxo-wifi.svg and prints a per-phase table.
"""
import csv, json, pathlib, statistics
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

D = pathlib.Path(__file__).parent
BG, FG, MUTED = "#1a1b26", "#c0caf5", "#565f89"
BLUE, GREEN, RED, ORANGE = "#7aa2f7", "#9ece6a", "#f7768e", "#e0af68"

pings = [(float(r["t_send_unix"]), float(r["rtt_ms"]) if r["rtt_ms"] else None) for r in csv.DictReader(open(D / "ping.csv"))]
start = json.load(open(D / "cycle_start.json"))
rep = json.load(open(D / "device_report.json"))
t_acc, u0 = start["accepted_unix"], start["response"]["started_uptime_s"]
to_unix = lambda u: t_acc + (u - u0)
t_ref = pings[0][0]

phases = []
for p in rep["phases"]:
    a, b = to_unix(p["start_uptime_s"]), to_unix(p["end_uptime_s"] or p["start_uptime_s"] + rep["period_s"])
    sel = [r for t, r in pings if a <= t < b]
    ok = [r for r in sel if r is not None]
    phases.append({
        **p, "a": a, "b": b, "n": len(sel), "lost": len(sel) - len(ok),
        "loss_pct": 100 * (len(sel) - len(ok)) / max(1, len(sel)),
        "rtt_med": statistics.median(ok) if ok else None,
        "rtt_p90": sorted(ok)[int(0.9 * (len(ok) - 1))] if ok else None,
    })

fig, (ax1, ax2, ax3) = plt.subplots(3, 1, figsize=(11, 8.5), sharex=True, facecolor=BG, gridspec_kw={"height_ratios": [3, 1.4, 1.4]})
for ax in (ax1, ax2, ax3):
    ax.set_facecolor(BG)
    ax.tick_params(colors=FG)
    for s in ax.spines.values():
        s.set_color(MUTED)
    ax.grid(color=MUTED, alpha=0.35, linewidth=0.6)
    for p in phases:
        if p["ocxo_on"]:
            ax.axvspan(p["a"] - t_ref, p["b"] - t_ref, color=ORANGE, alpha=0.13, linewidth=0)

ok_t = [t - t_ref for t, r in pings if r is not None]
ok_r = [r for t, r in pings if r is not None]
lost_t = [t - t_ref for t, r in pings if r is None]
ax1.scatter(ok_t, ok_r, s=5, color=BLUE, label="ping RTT")
ax1.scatter(lost_t, [2500] * len(lost_t), s=7, marker="|", color=RED, label="lost (2 s timeout)")
ax1.set_yscale("log")
ax1.set_ylim(2, 4000)
ax1.set_ylabel("RTT (ms, log)", color=FG)
ax1.set_title("After board rework (2026-10-25): Wi-Fi vs OCXO power (LEDs off, other loads unchanged)", color=FG, fontsize=11)
leg = ax1.legend(loc="upper left", facecolor=BG, edgecolor=MUTED, labelcolor=FG, fontsize=8)

mid = [((p["a"] + p["b"]) / 2 - t_ref) for p in phases]
w = [(p["b"] - p["a"]) * 0.8 for p in phases]
ax2.bar(mid, [p["loss_pct"] for p in phases], width=w, color=[RED if p["ocxo_on"] else GREEN for p in phases])
ax2.set_ylabel("loss %", color=FG)
ax2.set_ylim(0, 100)

rssi = [p["rssi_mean"] for p in phases]
ax3.bar(mid, [(r if r is not None else 0) + 100 for r in rssi], bottom=-100, width=w, color=[ORANGE if p["ocxo_on"] else BLUE for p in phases])
for p, x in zip(phases, mid):
    if p["rssi_mean"] is not None:
        ax3.text(x, p["rssi_mean"] + 1, f'{p["rssi_mean"]:.0f}', color=FG, ha="center", fontsize=8)
ax3.set_ylabel("RSSI (dBm)\ndevice-side", color=FG)
ax3.set_ylim(-100, -20)
ax3.set_xlabel("time (s); shaded = OCXO on", color=FG)

fig.tight_layout()
fig.savefig(D / "ocxo-wifi.svg", facecolor=BG)
fig.savefig(D / "ocxo-wifi.png", facecolor=BG, dpi=110)

print(f"{'phase':>5} {'ocxo':>4} {'pings':>5} {'loss%':>6} {'rtt_med':>8} {'rtt_p90':>8} {'rssi':>6} {'rssi_min':>8}")
for p in phases:
    f = lambda v, fmt: (fmt % v) if v is not None else "-"
    print(f"{p['index']:>5} {'ON' if p['ocxo_on'] else 'off':>4} {p['n']:>5} {p['loss_pct']:>6.1f} {f(p['rtt_med'],'%8.1f'):>8} {f(p['rtt_p90'],'%8.1f'):>8} {f(p['rssi_mean'],'%6.1f'):>6} {f(p['rssi_min'],'%8d'):>8}")
for on in (False, True):
    ps = [p for p in phases if p["ocxo_on"] == on]
    n, lost = sum(p["n"] for p in ps), sum(p["lost"] for p in ps)
    rs = [p["rssi_mean"] for p in ps if p["rssi_mean"] is not None]
    print(f"OCXO {'ON ' if on else 'off'}: {n} pings, loss {100*lost/max(1,n):.1f} %, mean RSSI {statistics.mean(rs):.1f} dBm" if rs else f"OCXO {'ON ' if on else 'off'}: {n} pings, loss {100*lost/max(1,n):.1f} %")
