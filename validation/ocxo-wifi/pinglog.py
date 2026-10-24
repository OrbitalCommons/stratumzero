#!/usr/bin/env python3
"""Ping a host at a fixed interval and log every send with its RTT (or loss) as CSV.

  pinglog.py HOST SECONDS OUT.csv [--interval 0.2]

Each request is sent from its own thread with a 2 s timeout, so a lost reply
never delays the schedule. Columns: t_send_unix, seq, rtt_ms (empty = lost).
"""
import argparse, csv, re, subprocess, threading, time

ap = argparse.ArgumentParser()
ap.add_argument("host"); ap.add_argument("seconds", type=float); ap.add_argument("out")
ap.add_argument("--interval", type=float, default=0.2)
a = ap.parse_args()
rows, lock = [], threading.Lock()

def one(seq, t):
    p = subprocess.run(["ping", "-c", "1", "-W", "2000", a.host], capture_output=True, text=True)
    m = re.search(r"time=([0-9.]+) ms", p.stdout)
    with lock:
        rows.append((t, seq, float(m.group(1)) if m else None))

t0 = time.time(); seq = 0; threads = []
while time.time() - t0 < a.seconds:
    t = t0 + seq * a.interval
    while time.time() < t:
        time.sleep(0.005)
    th = threading.Thread(target=one, args=(seq, time.time())); th.start(); threads.append(th)
    seq += 1
for th in threads:
    th.join()
rows.sort(key=lambda r: r[1])
with open(a.out, "w", newline="") as f:
    w = csv.writer(f); w.writerow(["t_send_unix", "seq", "rtt_ms"])
    for t, s, r in rows:
        w.writerow([f"{t:.3f}", s, "" if r is None else f"{r:.3f}"])
lost = sum(1 for r in rows if r[2] is None)
print(f"{len(rows)} pings, {lost} lost ({100*lost/max(1,len(rows)):.1f} %)")
