#!/usr/bin/env python3
"""Capture, import, and analyze per-unit StratumZero OCXO frequency aging logs.

Appends time-series frequency observations from `/api/status` (`time.model`) to
`devices/ocxo/<serial>.csv` so per-unit and per-OCXO-model long-term aging can
be quantified over weeks and months. Standard library only.

Examples:
  # Capture 20 samples (3 s apart) from a live unit and append to devices/ocxo/<serial>.csv
  python3 tools/record_ocxo.py capture http://192.168.1.42 --samples 20 --interval 3

  # Import a directory of raw `/api/status` JSON captures
  python3 tools/record_ocxo.py import ~/sz-captures/SZ-A-0004-2026-12-30 --serial SZ-A-0004

  # Quantify aging across all recorded units (and grouped by OCXO model)
  python3 tools/record_ocxo.py summary
  python3 tools/record_ocxo.py summary --soaked-only
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import json
import math
import statistics
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
OCXO_DIR = REPO_ROOT / "devices" / "ocxo"

DEFAULT_OCXO_PART = "AOC97FAJC-10.0000"
VALID_SOAK_STATES = ("cold_warmup", "warm_reboot", "soaked", "continuous_24h", "unknown")

CSV_COLUMNS = [
    "recorded_utc",
    "ocxo_part",
    "firmware",
    "uptime_s",
    "warmup_elapsed_s",
    "soak_state",
    "samples",
    "window_s",
    "nominal_hz",
    "est_hz_mean",
    "freq_offset_ppb_mean",
    "freq_offset_ppb_sd",
    "freq_offset_ppb_min",
    "freq_offset_ppb_max",
    "freq_sigma_ppb_mean",
    "jitter_rms_ns_mean",
    "anchors",
    "phase_inc",
    "gnss_sv_mean",
    "receiver_tacc_ns",
    "ambient_c",
    "method",
    "notes",
]


def normalize_host(host: str) -> str:
    host = host.strip().rstrip("/")
    if not host.startswith(("http://", "https://")):
        host = "http://" + host
    return host


def http_get_json(url: str, timeout: float = 10.0) -> dict[str, Any]:
    req = urllib.request.Request(url, headers={"Accept": "application/json"}, method="GET")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")
        raise SystemExit(f"HTTP {exc.code} GET {url}: {detail}") from exc
    except urllib.error.URLError as exc:
        raise SystemExit(f"Request failed (GET {url}): {exc.reason}") from exc


def parse_utc(ts: str) -> dt.datetime:
    s = ts.strip()
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    # Truncate sub-microsecond digits if present (Python 3.11+ handles 6 digits reliably)
    if "." in s:
        head, rest = s.split(".", 1)
        tz_idx = max(rest.find("+"), rest.find("-"))
        frac, tz = (rest[:tz_idx], rest[tz_idx:]) if tz_idx != -1 else (rest, "")
        s = f"{head}.{frac[:6]}{tz}"
    return dt.datetime.fromisoformat(s)


def infer_soak_state(warmup_elapsed_s: float) -> str:
    if warmup_elapsed_s >= 86400.0:
        return "continuous_24h"
    if warmup_elapsed_s >= 3600.0:
        return "soaked"
    return "cold_warmup"


def strip_fw_prefix(fw: str) -> str:
    fw = fw.strip()
    if fw.startswith("stratumzero-device "):
        return fw[len("stratumzero-device "):]
    return fw


def summarize_statuses(
    statuses: list[dict[str, Any]],
    *,
    ocxo_part: str,
    soak_state: str | None,
    ambient_c: float | None,
    method: str,
    notes: str,
) -> dict[str, str]:
    valid = [
        s for s in statuses
        if isinstance(s, dict)
        and isinstance(s.get("time"), dict)
        and isinstance(s["time"].get("model"), dict)
        and s["time"]["model"].get("est_hz") is not None
    ]
    if not valid:
        raise SystemExit("No valid /api/status samples with time.model.est_hz found.")

    first, last = valid[0], valid[-1]
    utcs = [s["time"].get("utc") for s in valid if s["time"].get("utc")]
    recorded_utc = utcs[0] if utcs else dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    # Trim nanoseconds to whole seconds for clean CSV timestamps
    try:
        recorded_utc = parse_utc(recorded_utc).astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        pass

    uptimes = [float(s["uptime_s"]) for s in valid if s.get("uptime_s") is not None]
    uptime_start = uptimes[0] if uptimes else 0.0
    window_s = max(0.0, uptimes[-1] - uptimes[0]) if len(uptimes) >= 2 else 0.0

    warmups = [
        float(s["power"]["warmup_elapsed_s"])
        for s in valid
        if isinstance(s.get("power"), dict) and s["power"].get("warmup_elapsed_s") is not None
    ]
    warmup_start = warmups[0] if warmups else uptime_start

    est_hzs = [float(s["time"]["model"]["est_hz"]) for s in valid]
    offsets = [float(s["time"]["model"]["freq_offset_ppb"]) for s in valid]
    sigmas = [float(s["time"]["model"]["freq_sigma_ppb"]) for s in valid]
    jitters = [float(s["time"]["model"]["jitter_rms_ns"]) for s in valid]
    anchors = [int(s["time"]["model"]["anchors"]) for s in valid if s["time"]["model"].get("anchors") is not None]
    svs = [int(s["gps"]["num_sv"]) for s in valid if isinstance(s.get("gps"), dict) and s["gps"].get("num_sv") is not None]
    taccs = [
        float(s["time"]["model"]["receiver_tacc_ns"])
        for s in valid
        if s["time"]["model"].get("receiver_tacc_ns") is not None
    ]
    phase_incs = [
        int(s["fpga"]["phase_inc"])
        for s in valid
        if isinstance(s.get("fpga"), dict) and s["fpga"].get("phase_inc") is not None
    ]

    nominal_hz = int(first["time"]["model"].get("nominal_hz", 10_000_000))
    fw = strip_fw_prefix(str(last.get("firmware", "")))
    off_sd = statistics.stdev(offsets) if len(offsets) >= 2 else 0.0
    resolved_soak = soak_state or infer_soak_state(warmup_start)

    return {
        "recorded_utc": recorded_utc,
        "ocxo_part": ocxo_part,
        "firmware": fw,
        "uptime_s": f"{uptime_start:.1f}",
        "warmup_elapsed_s": f"{warmup_start:.1f}",
        "soak_state": resolved_soak,
        "samples": str(len(valid)),
        "window_s": f"{window_s:.1f}",
        "nominal_hz": str(nominal_hz),
        "est_hz_mean": f"{statistics.mean(est_hzs):.6f}",
        "freq_offset_ppb_mean": f"{statistics.mean(offsets):.3f}",
        "freq_offset_ppb_sd": f"{off_sd:.3f}",
        "freq_offset_ppb_min": f"{min(offsets):.3f}",
        "freq_offset_ppb_max": f"{max(offsets):.3f}",
        "freq_sigma_ppb_mean": f"{statistics.mean(sigmas):.3f}",
        "jitter_rms_ns_mean": f"{statistics.mean(jitters):.2f}",
        "anchors": str(min(anchors)) if anchors else "",
        "phase_inc": str(phase_incs[-1]) if phase_incs else "",
        "gnss_sv_mean": f"{statistics.mean(svs):.1f}" if svs else "",
        "receiver_tacc_ns": f"{statistics.mean(taccs):.1f}" if taccs else "",
        "ambient_c": "" if ambient_c is None else f"{ambient_c:.1f}",
        "method": method,
        "notes": notes,
    }


def append_row(serial: str, row: dict[str, str], out_dir: Path = OCXO_DIR) -> Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    path = out_dir / f"{serial}.csv"
    write_header = not path.exists() or path.stat().st_size == 0
    with path.open("a", encoding="utf-8", newline="") as fh:
        writer = csv.DictWriter(fh, fieldnames=CSV_COLUMNS)
        if write_header:
            writer.writeheader()
        writer.writerow(row)
    return path


def resolve_serial(base: str, explicit: str | None) -> str:
    if explicit:
        return explicit.strip()
    try:
        cal = http_get_json(f"{base}/api/calibration", timeout=5.0)
        serial = str(cal.get("unit_serial", "")).strip()
        if serial:
            return serial
    except SystemExit:
        pass
    raise SystemExit("Could not determine unit_serial from /api/calibration; pass --serial SZ-A-XXXX.")


def cmd_capture(args: argparse.Namespace) -> int:
    base = normalize_host(args.host)
    serial = resolve_serial(base, args.serial)
    statuses: list[dict[str, Any]] = []
    for i in range(args.samples):
        st = http_get_json(f"{base}/api/status", timeout=args.timeout)
        state = st.get("state")
        lock = (st.get("time") or {}).get("lock")
        anchors = ((st.get("time") or {}).get("model") or {}).get("anchors", 0)
        if not args.allow_unqualified and (state != "RUN" or lock != "locked" or anchors < 64):
            raise SystemExit(
                f"Sample {i + 1}: device not ready for aging capture "
                f"(state={state}, lock={lock}, anchors={anchors}/64). "
                "Wait for full 64-anchor RUN lock or pass --allow-unqualified."
            )
        statuses.append(st)
        off = st["time"]["model"]["freq_offset_ppb"]
        sig = st["time"]["model"]["freq_sigma_ppb"]
        print(f"  [{i + 1:2d}/{args.samples}] uptime={st['uptime_s']:.1f}s offset={off:+.3f} ppb (sigma={sig:.3f} ppb)")
        if i + 1 < args.samples:
            time.sleep(args.interval)

    row = summarize_statuses(
        statuses,
        ocxo_part=args.ocxo_part,
        soak_state=args.soak_state,
        ambient_c=args.ambient_c,
        method="gnss_pps_timemodel",
        notes=args.notes,
    )
    if float(row["warmup_elapsed_s"]) < 3600.0:
        print(
            f"WARNING: warmup_elapsed_s={row['warmup_elapsed_s']}s (< 1 h). "
            "OCXO may still be drifting from warm-up; prefer >= 1 h soak for aging fits.",
            file=sys.stderr,
        )
    if args.dry_run:
        print(json.dumps(row, indent=2))
        return 0
    path = append_row(serial, row, out_dir=Path(args.dir))
    print(f"Appended {serial} observation ({row['freq_offset_ppb_mean']} ± {row['freq_offset_ppb_sd']} ppb) -> {path}")
    return 0


def load_status_files(src: Path) -> list[dict[str, Any]]:
    if src.is_dir():
        files = sorted(p for p in src.iterdir() if p.is_file() and p.suffix == ".json" and "status" in p.name)
        if not files:
            files = sorted(p for p in src.iterdir() if p.is_file() and p.suffix == ".json")
        out: list[dict[str, Any]] = []
        for f in files:
            doc = json.loads(f.read_text(encoding="utf-8"))
            if isinstance(doc, list):
                out.extend(doc)
            elif isinstance(doc, dict) and "time" in doc:
                out.append(doc)
        return out
    text = src.read_text(encoding="utf-8").strip()
    if text.startswith("["):
        return json.loads(text)
    if "\n" in text and text.splitlines()[0].strip().startswith("{"):
        return [json.loads(line) for line in text.splitlines() if line.strip()]
    return [json.loads(text)]


def cmd_import(args: argparse.Namespace) -> int:
    statuses = load_status_files(Path(args.source))
    row = summarize_statuses(
        statuses,
        ocxo_part=args.ocxo_part,
        soak_state=args.soak_state,
        ambient_c=args.ambient_c,
        method=args.method,
        notes=args.notes,
    )
    if args.dry_run:
        print(json.dumps(row, indent=2))
        return 0
    path = append_row(args.serial, row, out_dir=Path(args.dir))
    print(f"Imported {len(statuses)} samples for {args.serial} ({row['freq_offset_ppb_mean']} ppb) -> {path}")
    return 0


def ols_slope(xs: list[float], ys: list[float]) -> tuple[float, float] | None:
    """Return (slope, se_slope) for simple OLS y = a + b*x, or None if degenerate."""
    n = len(xs)
    if n < 2:
        return None
    mx = statistics.mean(xs)
    my = statistics.mean(ys)
    sxx = sum((x - mx) ** 2 for x in xs)
    if sxx <= 0.0:
        return None
    sxy = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    slope = sxy / sxx
    if n == 2:
        return slope, float("nan")
    intercept = my - slope * mx
    rss = sum((y - (intercept + slope * x)) ** 2 for x, y in zip(xs, ys))
    se = math.sqrt(rss / (n - 2) / sxx)
    return slope, se


def cmd_summary(args: argparse.Namespace) -> int:
    root = Path(args.dir)
    if args.serials:
        files = [root / f"{s}.csv" for s in args.serials]
    else:
        files = sorted(root.glob("*.csv")) if root.exists() else []
    if not files:
        print(f"No OCXO aging logs found in {root}.")
        return 0

    by_part: dict[str, list[tuple[str, float, float | None]]] = defaultdict(list)

    for path in files:
        if not path.exists():
            print(f"Missing: {path}", file=sys.stderr)
            continue
        serial = path.stem
        with path.open("r", encoding="utf-8", newline="") as fh:
            rows = list(csv.DictReader(fh))
        if args.soaked_only:
            rows = [r for r in rows if r.get("soak_state") in ("soaked", "continuous_24h")]
        if not rows:
            print(f"{serial}: 0 matching observations")
            continue

        points: list[tuple[dt.datetime, float, dict[str, str]]] = []
        for r in rows:
            try:
                t = parse_utc(r["recorded_utc"])
                y = float(r["freq_offset_ppb_mean"])
                points.append((t, y, r))
            except (KeyError, ValueError):
                continue
        points.sort(key=lambda p: p[0])
        if not points:
            print(f"{serial}: no parseable rows")
            continue

        t0, y0, r0 = points[0]
        t1, y1, r1 = points[-1]
        span_days = (t1 - t0).total_seconds() / 86400.0
        part = r1.get("ocxo_part") or DEFAULT_OCXO_PART

        print(f"{serial}  (OCXO: {part}, {len(points)} obs, span {span_days:.2f} d)")
        print(f"  first : {r0['recorded_utc']}  {y0:+8.3f} ppb  ({r0.get('soak_state', '?')}, uptime {r0.get('uptime_s', '?')} s)")
        if len(points) > 1:
            print(f"  latest: {r1['recorded_utc']}  {y1:+8.3f} ppb  ({r1.get('soak_state', '?')}, uptime {r1.get('uptime_s', '?')} s)")
            print(f"  delta : {y1 - y0:+8.3f} ppb over {span_days:.3f} days")
        rate_day: float | None = None
        if span_days >= args.min_span_days:
            xs = [(t - t0).total_seconds() / 86400.0 for t, _, _ in points]
            ys = [y for _, y, _ in points]
            fit = ols_slope(xs, ys)
            if fit is not None:
                rate_day, se = fit
                se_str = f" ± {se:.3f}" if not math.isnan(se) else ""
                print(f"  aging : {rate_day:+.3f}{se_str} ppb/day  ({rate_day * 365.25:+.1f} ppb/yr projected)")
        elif len(points) > 1:
            print(f"  aging : span < {args.min_span_days:g} day(s) — too short for aging rate estimate")
        by_part[part].append((serial, y1, rate_day))

    if len(by_part) >= 1:
        print("\nBy OCXO model:")
        for part, entries in sorted(by_part.items()):
            offsets = [y for _, y, _ in entries]
            rates = [r for _, _, r in entries if r is not None]
            rate_msg = (
                f"mean aging {statistics.mean(rates):+.3f} ppb/day ({statistics.mean(rates) * 365.25:+.1f} ppb/yr)"
                if rates
                else "aging rate pending longer span"
            )
            print(
                f"  {part}: {len(entries)} unit(s), latest offset mean {statistics.mean(offsets):+.2f} ppb "
                f"(min {min(offsets):+.2f}, max {max(offsets):+.2f}); {rate_msg}"
            )
    return 0


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description="Record and analyze per-unit StratumZero OCXO frequency aging.")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_cap = sub.add_parser("capture", help="Poll /api/status from a live unit and append an aging observation")
    p_cap.add_argument("host", help="Device URL or IP (e.g. http://192.168.1.42)")
    p_cap.add_argument("--serial", help="Unit serial (default: read from /api/calibration)")
    p_cap.add_argument("--ocxo-part", default=DEFAULT_OCXO_PART, help=f"OCXO part number (default: {DEFAULT_OCXO_PART})")
    p_cap.add_argument("--samples", type=int, default=20, help="Number of /api/status samples to average (default: 20)")
    p_cap.add_argument("--interval", type=float, default=3.0, help="Seconds between samples (default: 3.0)")
    p_cap.add_argument("--timeout", type=float, default=10.0, help="HTTP timeout in seconds (default: 10)")
    p_cap.add_argument("--soak-state", choices=VALID_SOAK_STATES, help="Override inferred soak state")
    p_cap.add_argument("--ambient-c", type=float, help="Ambient temperature in deg C (optional)")
    p_cap.add_argument("--notes", default="", help="Freeform measurement notes")
    p_cap.add_argument("--allow-unqualified", action="store_true", help="Allow capture before RUN/locked/64 anchors")
    p_cap.add_argument("--dir", default=str(OCXO_DIR), help="Output directory (default: devices/ocxo)")
    p_cap.add_argument("--dry-run", action="store_true", help="Print JSON row without writing CSV")
    p_cap.set_defaults(func=cmd_capture)

    p_imp = sub.add_parser("import", help="Import raw /api/status JSON file(s) into a unit's aging CSV")
    p_imp.add_argument("source", help="Directory of status JSON files, JSON array, JSONL, or single status JSON")
    p_imp.add_argument("--serial", required=True, help="Unit serial (e.g. SZ-A-0004)")
    p_imp.add_argument("--ocxo-part", default=DEFAULT_OCXO_PART, help=f"OCXO part number (default: {DEFAULT_OCXO_PART})")
    p_imp.add_argument("--soak-state", choices=VALID_SOAK_STATES, help="Override inferred soak state")
    p_imp.add_argument("--ambient-c", type=float, help="Ambient temperature in deg C (optional)")
    p_imp.add_argument("--method", default="gnss_pps_timemodel", help="Measurement method label")
    p_imp.add_argument("--notes", default="", help="Freeform measurement notes")
    p_imp.add_argument("--dir", default=str(OCXO_DIR), help="Output directory (default: devices/ocxo)")
    p_imp.add_argument("--dry-run", action="store_true", help="Print JSON row without writing CSV")
    p_imp.set_defaults(func=cmd_import)

    p_sum = sub.add_parser("summary", help="Compute aging rates per unit and per OCXO model")
    p_sum.add_argument("serials", nargs="*", help="Specific unit serials (default: all CSVs in devices/ocxo)")
    p_sum.add_argument("--dir", default=str(OCXO_DIR), help="Directory containing <serial>.csv files")
    p_sum.add_argument("--soaked-only", action="store_true", help="Only include soaked / continuous_24h rows")
    p_sum.add_argument("--min-span-days", type=float, default=1.0, help="Min days between first/last obs to fit aging rate (default: 1.0)")
    p_sum.set_defaults(func=cmd_summary)

    return ap


def main() -> int:
    ap = build_parser()
    args = ap.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
