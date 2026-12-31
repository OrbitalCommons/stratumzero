#!/usr/bin/env python3
"""Read, write, verify, and archive per-unit StratumZero timing calibration.

Talks to a StratumZero unit over HTTP (`/api/calibration`) using only the
Python standard library. Persists values into the device's durable `sz_cal`
NVS namespace (which survives OTA and USB application flashes) and waits for
the MAX-M10S `CFG-TP-ANT_CABLEDELAY` readback and FPGA `ALIGN_PRESET` sync.

Examples:
  # Read active calibration from a device
  python3 tools/calibrate_device.py get http://192.168.1.42

  # Apply from a checked-in per-unit JSON file
  python3 tools/calibrate_device.py apply http://192.168.1.42 \\
      --file devices/calibration/SZ-A-0001.json

  # Apply freshly measured bench values and archive to devices/calibration/
  python3 tools/calibrate_device.py apply http://192.168.1.42 \\
      --serial SZ-A-0003 \\
      --ant-cable 35 --led-ton 89 --led-toff 178 --trig-out 19 --trig-in 698 \\
      --notes "bench cal: 3m puck, photodiode, 30cm RG316" \\
      --save devices/calibration/SZ-A-0003.json

  # Clear persisted NVS calibration (revert to computed stackup defaults)
  python3 tools/calibrate_device.py reset http://192.168.1.42
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

CALIBRATION_KEYS = (
    "schema_version",
    "source",
    "unit_serial",
    "measured_utc",
    "notes",
    "ant_cable_delay_ns",
    "led_ton_ns",
    "led_toff_ns",
    "trig_out_delay_ns",
    "trig_in_delay_ns",
)


def normalize_host(host: str) -> str:
    host = host.strip().rstrip("/")
    if not host.startswith(("http://", "https://")):
        host = "http://" + host
    return host


def http_json(method: str, url: str, body: dict[str, Any] | None = None, timeout: float = 10.0) -> dict[str, Any]:
    data = json.dumps(body).encode("utf-8") if body is not None else None
    headers = {"Accept": "application/json"}
    if data is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8")
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")
        raise SystemExit(f"HTTP {exc.code} {method} {url}: {detail}") from exc
    except urllib.error.URLError as exc:
        raise SystemExit(f"Request failed ({method} {url}): {exc.reason}") from exc


def extract_record(doc: dict[str, Any]) -> dict[str, Any]:
    return {k: doc[k] for k in CALIBRATION_KEYS if k in doc}


def save_record(path: Path, doc: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    record = extract_record(doc)
    path.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    print(f"Saved calibration record to {path}")


def print_summary(doc: dict[str, Any]) -> None:
    applied = doc.get("applied", {})
    print(f"Unit serial        : {doc.get('unit_serial') or '(unset)'}")
    print(f"Source / persisted : {doc.get('source')} / persisted={doc.get('persisted')}")
    print(f"Measured UTC       : {doc.get('measured_utc') or '(unset)'}")
    print(f"Notes              : {doc.get('notes') or '(none)'}")
    print(f"ant_cable_delay_ns : {doc.get('ant_cable_delay_ns')} ns  (GPS readback: {applied.get('gps_ant_cable_delay_ns')} ns, phase={applied.get('gps_config_phase')})")
    print(f"led_ton_ns         : {doc.get('led_ton_ns')} ns  (expected residual: {applied.get('expected_led_on_err_ns')} ns)")
    print(f"led_toff_ns        : {doc.get('led_toff_ns')} ns  (expected residual: {applied.get('expected_led_off_err_ns')} ns)")
    print(f"display_advance_ns : {applied.get('display_advance_ns')} ns  (ALIGN_PRESET={applied.get('align_preset')}, supported={applied.get('align_preset_supported')})")
    print(f"trig_out_delay_ns  : {doc.get('trig_out_delay_ns')} ns")
    print(f"trig_in_delay_ns   : {doc.get('trig_in_delay_ns')} ns")


def wait_for_sync(base_url: str, want_ant_cable: int, timeout_s: float) -> dict[str, Any]:
    deadline = time.monotonic() + timeout_s
    doc = http_json("GET", f"{base_url}/api/calibration")
    while time.monotonic() < deadline:
        applied = doc.get("applied", {})
        gps_cable = applied.get("gps_ant_cable_delay_ns")
        if gps_cable == want_ant_cable:
            return doc
        time.sleep(0.25)
        doc = http_json("GET", f"{base_url}/api/calibration")
    return doc


def cmd_get(args: argparse.Namespace) -> int:
    base = normalize_host(args.host)
    doc = http_json("GET", f"{base}/api/calibration")
    if args.json:
        print(json.dumps(doc, indent=2))
    else:
        print_summary(doc)
    if args.save:
        save_record(Path(args.save), doc)
    return 0


def cmd_apply(args: argparse.Namespace) -> int:
    base = normalize_host(args.host)
    payload: dict[str, Any] = {}
    if args.file:
        raw = json.loads(Path(args.file).read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            raise SystemExit(f"{args.file} must contain a JSON object")
        for k in CALIBRATION_KEYS:
            if k in raw:
                payload[k] = raw[k]

    if args.serial is not None:
        payload["unit_serial"] = args.serial
    if args.source is not None:
        payload["source"] = args.source
    if args.measured_utc is not None:
        payload["measured_utc"] = args.measured_utc
    elif not payload.get("measured_utc") and payload.get("source", "measured") == "measured":
        payload["measured_utc"] = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    if args.notes is not None:
        payload["notes"] = args.notes
    if args.ant_cable is not None:
        payload["ant_cable_delay_ns"] = args.ant_cable
    if args.led_ton is not None:
        payload["led_ton_ns"] = args.led_ton
    if args.led_toff is not None:
        payload["led_toff_ns"] = args.led_toff
    if args.trig_out is not None:
        payload["trig_out_delay_ns"] = args.trig_out
    if args.trig_in is not None:
        payload["trig_in_delay_ns"] = args.trig_in

    if not payload:
        raise SystemExit("Nothing to apply: pass --file and/or calibration flags.")

    doc = http_json("POST", f"{base}/api/calibration", payload)
    if args.wait > 0:
        doc = wait_for_sync(base, int(doc["ant_cable_delay_ns"]), args.wait)

    if args.json:
        print(json.dumps(doc, indent=2))
    else:
        print_summary(doc)

    # Verify readback matches requested fields
    mismatches = []
    for k in ("ant_cable_delay_ns", "led_ton_ns", "led_toff_ns", "trig_out_delay_ns", "trig_in_delay_ns"):
        if k in payload and doc.get(k) != payload[k]:
            mismatches.append(f"{k}: wanted {payload[k]}, got {doc.get(k)}")
    if mismatches:
        raise SystemExit("Verification mismatch: " + "; ".join(mismatches))

    gps_cable = doc.get("applied", {}).get("gps_ant_cable_delay_ns")
    if args.wait > 0 and gps_cable != doc.get("ant_cable_delay_ns"):
        print(
            f"WARNING: GPS CFG-TP-ANT_CABLEDELAY readback is {gps_cable} ns "
            f"(wanted {doc.get('ant_cable_delay_ns')} ns); receiver may still be starting up.",
            file=sys.stderr,
        )

    if args.save:
        save_record(Path(args.save), doc)
    return 0


def cmd_reset(args: argparse.Namespace) -> int:
    base = normalize_host(args.host)
    doc = http_json("DELETE", f"{base}/api/calibration")
    if args.wait > 0:
        doc = wait_for_sync(base, int(doc["ant_cable_delay_ns"]), args.wait)
    if args.json:
        print(json.dumps(doc, indent=2))
    else:
        print_summary(doc)
    return 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="Read/write/verify StratumZero per-unit timing calibration.")
    sub = p.add_subparsers(dest="cmd", required=True)

    p_get = sub.add_parser("get", help="Read current calibration from device")
    p_get.add_argument("host", help="Device host or URL (e.g. 192.168.1.42 or http://127.0.0.1:8080)")
    p_get.add_argument("--save", help="Write calibration record JSON to this path")
    p_get.add_argument("--json", action="store_true", help="Print full raw JSON response")
    p_get.set_defaults(func=cmd_get)

    p_apply = sub.add_parser("apply", help="Write calibration to device NVS and verify sync")
    p_apply.add_argument("host", help="Device host or URL")
    p_apply.add_argument("--file", help="Load base calibration fields from a JSON file")
    p_apply.add_argument("--serial", help="Unit serial (e.g. SZ-A-0003)")
    p_apply.add_argument("--source", choices=["measured", "computed_default"], help="Calibration provenance")
    p_apply.add_argument("--measured-utc", help="RFC3339 UTC timestamp (defaults to now UTC)")
    p_apply.add_argument("--notes", help="Short measurement notes (max 64 bytes)")
    p_apply.add_argument("--ant-cable", type=int, help="GNSS antenna cable delay in ns (CFG-TP-ANT_CABLEDELAY)")
    p_apply.add_argument("--led-ton", type=int, help="LED optical turn-ON delay in ns")
    p_apply.add_argument("--led-toff", type=int, help="LED optical turn-OFF delay in ns")
    p_apply.add_argument("--trig-out", type=int, help="J7 trigger-out electrical delay in ns")
    p_apply.add_argument("--trig-in", type=int, help="J6 trigger-in analog front-end delay in ns")
    p_apply.add_argument("--wait", type=float, default=5.0, help="Seconds to wait for MAX-M10S readback (default 5)")
    p_apply.add_argument("--save", help="Archive verified calibration record JSON to this path")
    p_apply.add_argument("--json", action="store_true", help="Print full raw JSON response")
    p_apply.set_defaults(func=cmd_apply)

    p_reset = sub.add_parser("reset", help="Clear persisted NVS calibration and revert to computed defaults")
    p_reset.add_argument("host", help="Device host or URL")
    p_reset.add_argument("--wait", type=float, default=5.0, help="Seconds to wait for MAX-M10S readback (default 5)")
    p_reset.add_argument("--json", action="store_true", help="Print full raw JSON response")
    p_reset.set_defaults(func=cmd_reset)

    return p


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
