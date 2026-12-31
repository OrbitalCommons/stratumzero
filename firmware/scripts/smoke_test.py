#!/usr/bin/env python3
"""End-to-end smoke test of the calibrator HTTP API, SSE stream and NTP server.

Works against the host simulator (scripts/run_host_sim.sh) and the firmware
running in the Espressif emulator (scripts/emu_run.sh). Standard library only.

    smoke_test.py --base http://127.0.0.1:8080 --ntp 127.0.0.1:12300 [--expect-sim]

Exits non-zero on the first failed check. Does not touch hardware.
"""
import argparse
import json
import socket
import struct
import sys
import time
import urllib.error
import urllib.request

NTP_UNIX = 2208988800
ok_count = 0


def check(cond, msg):
    global ok_count
    if not cond:
        print(f"FAIL: {msg}")
        sys.exit(1)
    ok_count += 1
    print(f"ok   {msg}")


def req(base, method, path, body=None, timeout=40):
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(base + path, data=data, method=method, headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            raw = resp.read()
            ct = resp.headers.get("Content-Type", "")
            return resp.status, (json.loads(raw) if "json" in ct else raw.decode())
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except Exception:
            return e.code, raw.decode()


def ntp_query(host, port, timeout=3.0):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.settimeout(timeout)
    t1 = time.time()
    tx = int((t1 + NTP_UNIX) * 2**32)
    pkt = bytes([0x23, 0, 6, 0]) + b"\0" * 36 + struct.pack(">Q", tx)
    s.sendto(pkt, (host, port))
    data, _ = s.recvfrom(128)
    t4 = time.time()
    s.close()
    li_vn_mode, stratum, poll, prec = data[0], data[1], data[2], struct.unpack("b", data[3:4])[0]
    root_disp = struct.unpack(">I", data[8:12])[0] / 65536.0
    refid = data[12:16]
    orig, rx, txs = struct.unpack(">QQQ", data[24:48])
    t2 = rx / 2**32 - NTP_UNIX
    t3 = txs / 2**32 - NTP_UNIX
    offset = ((t2 - t1) + (t3 - t4)) / 2
    delay = (t4 - t1) - (t3 - t2)
    return {"li": li_vn_mode >> 6, "vn": (li_vn_mode >> 3) & 7, "mode": li_vn_mode & 7, "stratum": stratum, "precision": prec,
            "root_dispersion": root_disp, "refid": refid, "origin_echo": orig == tx, "offset": offset, "delay": delay}


def read_sse(base, path, n, timeout):
    r = urllib.request.Request(base + path)
    events = []
    deadline = time.time() + timeout
    with urllib.request.urlopen(r, timeout=timeout) as resp:
        check(resp.headers.get("Content-Type", "").startswith("text/event-stream"), "SSE content type")
        buf = {}
        while len(events) < n and time.time() < deadline:
            line = resp.readline().decode().rstrip("\n")
            if line.startswith("event:"):
                buf["event"] = line[6:].strip()
            elif line.startswith("data:"):
                buf["data"] = json.loads(line[5:].strip())
            elif line == "" and buf:
                events.append(buf)
                buf = {}
    return events


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default="http://127.0.0.1:8080")
    ap.add_argument("--ntp", default="127.0.0.1:12300", help="host:port, or 'none' to skip")
    ap.add_argument("--run-timeout", type=float, default=120, help="seconds to wait for state RUN")
    ap.add_argument("--expect-sim", action="store_true", help="require simulated hardware (host clock is the truth)")
    ap.add_argument("--clock-tolerance", type=float, default=0.25, help="max |device UTC - host clock| in s (sim only)")
    a = ap.parse_args()
    base = a.base.rstrip("/")

    st, html = req(base, "GET", "/")
    check(st == 200 and "<title>StratumZero" in html, "GET / serves the web UI")
    check("https://" not in html and 'src="http' not in html and "href=\"http" not in html, "web UI has no external resources")

    t0 = time.time()
    while True:
        st, s = req(base, "GET", "/api/status")
        if st != 200:
            check(False, f"GET /api/status returned {st}")
        if s.get("state") == "RUN":
            break
        if s.get("fault"):
            check(False, f"device faulted: {s['fault']} log={req(base, 'GET', '/api/log')[1]}")
        if time.time() - t0 > a.run_timeout:
            check(False, f"state RUN within {a.run_timeout}s (stuck in {s.get('state')}: {s.get('blocked')})")
        time.sleep(1)
    check(True, f"reached RUN after {time.time() - t0:.1f}s")
    if a.expect_sim:
        check(s["simulated"] is True, "status reports simulated hardware")
    check(s["fpga"]["info"]["id"] == 0x4743414C, "FPGA ID reads 'GCAL' over the SPI ABI")
    check(s["gps"]["configured"] and s["gps"]["baud"] == 115200, "receiver configured (VALSET+ACK+VALGET) and switched to 115200")
    check(s["power"]["pd_authorized"], "PD 5V contract (1.5A or more) authorised")

    st, t = req(base, "GET", "/api/time")
    check(st == 200 and t["valid"], f"GET /api/time valid: {t.get('utc')} ±{t.get('uncertainty_ns', 0):.0f} ns")
    if a.expect_sim:
        dev = t["unix_ns"] / 1e9
        check(abs(dev - time.time()) < a.clock_tolerance, f"device UTC within {a.clock_tolerance}s of host clock (diff {dev - time.time():+.4f}s)")

    st, g = req(base, "GET", "/api/gps")
    check(st == 200 and g["nav_pvt"]["fix_type"] == 3 and g["tim_tp"] is not None, "GET /api/gps has NAV-PVT 3D fix and TIM-TP")

    # time marks: cursor + long-poll
    st, tm = req(base, "GET", "/api/timemarks?since=0")
    check(st == 200 and "timemarks" in tm, f"GET /api/timemarks ({len(tm['timemarks'])} marks, next={tm['next']})")
    nxt = tm["next"]
    t1 = time.time()
    st, lp = req(base, "GET", f"/api/timemarks?since={nxt}&wait=20")
    check(st == 200 and len(lp["timemarks"]) >= 1, f"long-poll returned a new time mark after {time.time() - t1:.1f}s")
    m = lp["timemarks"][0]
    check(m["status"] in ("matched", "matched_by_count", "unmatched"), f"time mark join status {m['status']} delta_ns={m['fpga']['delta_ns']}")

    # SSE stream
    ev = read_sse(base, f"/api/stream?since={nxt}", 1, 20)
    check(len(ev) >= 1 and ev[0]["event"] == "timemark", "SSE stream delivers timemark events")

    st, e = req(base, "GET", "/api/events?since=0&limit=50")
    check(st == 200 and any(x["type"] == "pps" for x in e["events"]), "GET /api/events includes PPS records")

    # trigger output (loops back into the input in the simulator)
    st, r = req(base, "POST", "/api/trigger/out", {"in_ms": 800, "width_us": 200})
    check(st == 202, f"POST /api/trigger/out scheduled at {r.get('at_utc')}")
    at_gps = r["scheduled"]["at_gps_ns"]
    time.sleep(2.0)
    st, e = req(base, "GET", "/api/events?since=0&type=trig_out&limit=500")
    outs = [x for x in e["events"] if x["gps_ns"] is not None and abs(x["gps_ns"] - at_gps) < 1000]
    check(len(outs) == 1, f"FPGA reported the output pulse at the scheduled time (err {outs[0]['gps_ns'] - at_gps if outs else None} ns)")
    st, r = req(base, "POST", "/api/trigger/out", {"at_gps_ns": 5})
    check(st == 422, "late trigger request rejected with 422")

    # display
    st, d = req(base, "POST", "/api/display", {"mode": "pattern", "pattern": "0x8001", "brightness_pct": 25})
    check(st == 200 and d["pattern"] == "0x8001", "POST /api/display pattern")
    time.sleep(0.5)
    st, s = req(base, "GET", "/api/status")
    check(s["fpga"]["display_word"] == "0x8001", "FPGA display word follows the pattern")
    st, d = req(base, "POST", "/api/display", {"tz_mode": "local", "utc_offset_min": -480})
    check(st == 200 and d["tz_mode"] == "local" and d["active_utc_offset_min"] == -480 and d["tz_label"] == "UTC-8", "POST /api/display local UTC-8")
    st, d = req(base, "POST", "/api/display", {"tz_mode": "utc"})
    check(st == 200 and d["tz_mode"] == "utc" and d["utc_offset_min"] == -480 and d["active_utc_offset_min"] == 0 and d["tz_label"] == "UTC", "POST /api/display UTC toggle preserves offset")
    st, _ = req(base, "POST", "/api/display", {"utc_offset_min": 900})
    check(st == 400, "out-of-range utc_offset_min rejected with 400")
    st, d = req(base, "POST", "/api/display", {"mode": "time", "tz_mode": "utc", "utc_offset_min": 0})
    check(st == 200 and d["mode"] == "time" and d["active_utc_offset_min"] == 0, "display back to time mode (UTC)")

    # calibration session
    st, r = req(base, "POST", "/api/calibration/session", {"action": "start", "name": "smoke", "edges": "both"})
    check(st == 201, f"session started id={r.get('id')}")
    st, r = req(base, "POST", "/api/trigger/out", {"in_ms": 300, "width_us": 5000, "period_us": 250000, "count": 6})
    check(st == 202, f"periodic output (6 pulses, 4 Hz) scheduled: {r}")
    time.sleep(4.0)
    st, r = req(base, "POST", "/api/calibration/session", {"action": "stop"})
    evs = r.get("events", [])
    check(st == 200 and len(evs) >= 4, f"session stopped with {len(evs)} timestamped edges")
    check(all(x["utc"] for x in evs), "every session edge has a UTC timestamp")
    print("     first edges:", [f"{x['edge']} {x['utc']} ±{x['uncertainty_ns']:.0f}ns" for x in evs[:3]])

    # NTP
    if a.ntp != "none":
        host, port = a.ntp.rsplit(":", 1)
        n = ntp_query(host, int(port))
        check(n["mode"] == 4 and n["origin_echo"], "NTP reply is server mode and echoes origin timestamp")
        check(n["stratum"] == 1 and n["refid"] == b"GPS\0" and n["li"] in (0, 1, 2), f"NTP stratum 1, refid GPS, LI={n['li']}")
        print(f"     NTP offset {n['offset'] * 1e3:+.3f} ms delay {n['delay'] * 1e3:.3f} ms root dispersion {n['root_dispersion'] * 1e6:.1f} us")
        if a.expect_sim:
            check(abs(n["offset"]) < a.clock_tolerance, f"NTP offset vs host clock < {a.clock_tolerance}s")

    st, _ = req(base, "GET", "/api/does-not-exist")
    check(st == 404, "unknown endpoint 404")
    print(f"\nPASS: {ok_count} checks")


if __name__ == "__main__":
    main()
