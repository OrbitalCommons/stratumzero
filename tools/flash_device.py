#!/usr/bin/env python3
"""USB factory flasher and ESP-IDF NVS v2 calibration partition generator for StratumZero.

Generates a 16 KiB (`0x4000`) ESP-IDF NVS v2 partition containing the unit's
CRC32-protected `SZC1` calibration blob under namespace `"sz_cal"` / key
`"cal_v1"` (matching `firmware/core/src/cal.rs` and `firmware/device/src/cal.rs`),
and flashes firmware + per-unit calibration over USB using `esptool` (default,
recommended for the ESP32-S2 USB-OTG ROM) or `espflash`.

Device lookup order when writing NVS calibration:
  1. `--calibration <file.json>` (explicit calibration record)
  2. `--serial <SZ-A-XXXX>` -> `devices/calibration/<serial>.json`
  3. Auto-detect MAC from the attached ESP32-S2 -> `devices/ledger.csv` ->
     `devices/calibration/<serial>.json`

Examples:
  # Generate a standalone 16 KiB NVS binary without touching hardware
  python3 tools/flash_device.py --serial SZ-A-0001 --emit-nvs /tmp/sz0001-nvs.bin

  # Full factory flash (merged image at 0x0 with per-unit calibration patched into NVS 0x9000)
  python3 tools/flash_device.py -p /dev/ttyACM0 \\
      --full-flash firmware/build/stratumzero-esp32s2-merged.bin

  # App-only USB flash (leaves existing NVS calibration untouched)
  python3 tools/flash_device.py -p /dev/ttyACM0 \\
      --app firmware/build/stratumzero-esp32s2-app.bin

  # App + calibration NVS flash in one command
  python3 tools/flash_device.py -p /dev/ttyACM0 --serial SZ-A-0001 \\
      --app firmware/build/stratumzero-esp32s2-app.bin --write-nvs

  # Write ONLY the per-unit calibration NVS partition at 0x9000
  python3 tools/flash_device.py -p /dev/ttyACM0 --serial SZ-A-0001 --nvs-only
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path
from typing import Any

# ---- StratumZero calibration binary blob constants (firmware/core/src/cal.rs) ----
CAL_MAGIC = b"SZC1"
CAL_SCHEMA_VERSION = 1
CAL_BINARY_LEN = 156

NVS_NAMESPACE = "sz_cal"
NVS_KEY = "cal_v1"

# ---- Partition layout (firmware/device/partitions_4mb.csv) ----
NVS_OFFSET = 0x9000
NVS_SIZE = 0x4000
APP_OFFSET = 0x10000
BOOTLOADER_OFFSET = 0x1000
ESP_IMAGE_MAGIC = 0xE9

# ---- Validation ranges (must match firmware/core/src/cal.rs) ----
ANT_CABLE_RANGE = (-10_000, 10_000)
LED_DELAY_RANGE = (-5_000, 13_000)
TRIG_OUT_RANGE = (-10_000, 10_000)
TRIG_IN_RANGE = (-10_000, 50_000)

SOURCE_TO_U8 = {
    "computed_default": 0,
    "measured": 1,
}
U8_TO_SOURCE = {v: k for k, v in SOURCE_TO_U8.items()}

# ---- ESP-IDF NVS v2 format constants (esp-idf-nvs-partition-gen / nvs_types.hpp) ----
NVS_PAGE_SIZE = 4096
NVS_HEADER_SIZE = 32
NVS_BITMAP_OFFSET = 32
NVS_BITMAP_SIZE = 32
NVS_FIRST_ENTRY_OFFSET = 64
NVS_ENTRY_SIZE = 32
NVS_MAX_ENTRIES = 126

NVS_PAGE_ACTIVE = 0xFFFFFFFE
NVS_PAGE_FULL = 0xFFFFFFFC
NVS_PAGE_EMPTY = 0xFFFFFFFF
NVS_VERSION2 = 0xFE

NVS_TYPE_U8 = 0x01
NVS_TYPE_BLOB_DATA = 0x42
NVS_TYPE_BLOB_IDX = 0x48
NVS_CHUNK_ANY = 0xFF

MAC_RE = re.compile(r"([0-9a-fA-F]{2}(?:[:-][0-9a-fA-F]{2}){5})")


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def ieee_crc32(data: bytes) -> int:
    """Standard IEEE CRC-32 matching `firmware/core/src/ice40.rs::crc32`."""
    return zlib.crc32(data, 0) & 0xFFFFFFFF


def nvs_crc32(data: bytes) -> int:
    """ESP-IDF NVS CRC-32 (`esp_rom_crc32_le(UINT32_MAX, data, len)`).

    Matches `esp_idf_nvs_partition_gen/nvs_partition_gen.py`:
    `zlib.crc32(data, 0xFFFFFFFF) & 0xFFFFFFFF`.
    """
    return zlib.crc32(data, 0xFFFFFFFF) & 0xFFFFFFFF


def _utf8_trunc(text: str, max_bytes: int) -> bytes:
    """Truncate `text` to at most `max_bytes` UTF-8 bytes on a char boundary."""
    raw = text.encode("utf-8")
    if len(raw) <= max_bytes:
        return raw
    # Walk backwards until valid UTF-8 boundary (mirrors Rust FixedStr::from_str_trunc)
    end = max_bytes
    while end > 0 and (raw[end] & 0xC0) == 0x80:
        end -= 1
    return raw[:end]


def _require_int_in_range(record: dict[str, Any], key: str, lo: int, hi: int) -> int:
    if key not in record:
        raise ValueError(f"calibration record missing required field '{key}'")
    val = record[key]
    if isinstance(val, bool) or not isinstance(val, int):
        raise ValueError(f"calibration field '{key}' must be an integer, got {val!r}")
    if not (lo <= val <= hi):
        raise ValueError(f"calibration field '{key}'={val} out of range {lo}..={hi}")
    return val


def validate_calibration_record(record: dict[str, Any]) -> dict[str, Any]:
    """Validate and normalize a calibration JSON dictionary."""
    if not isinstance(record, dict):
        raise ValueError("calibration record must be a JSON object")

    schema_version = record.get("schema_version", CAL_SCHEMA_VERSION)
    if isinstance(schema_version, bool) or schema_version != CAL_SCHEMA_VERSION:
        raise ValueError(f"unsupported schema_version: {schema_version!r} (expected {CAL_SCHEMA_VERSION})")

    source = record.get("source", "measured")
    if source not in SOURCE_TO_U8:
        raise ValueError(f"invalid source: {source!r} (expected one of {sorted(SOURCE_TO_U8)})")

    for str_key in ("unit_serial", "measured_utc", "notes"):
        val = record.get(str_key, "")
        if not isinstance(val, str):
            raise ValueError(f"calibration field '{str_key}' must be a string")

    return {
        "schema_version": CAL_SCHEMA_VERSION,
        "source": source,
        "unit_serial": record.get("unit_serial", ""),
        "measured_utc": record.get("measured_utc", ""),
        "notes": record.get("notes", ""),
        "ant_cable_delay_ns": _require_int_in_range(record, "ant_cable_delay_ns", *ANT_CABLE_RANGE),
        "led_ton_ns": _require_int_in_range(record, "led_ton_ns", *LED_DELAY_RANGE),
        "led_toff_ns": _require_int_in_range(record, "led_toff_ns", *LED_DELAY_RANGE),
        "trig_out_delay_ns": _require_int_in_range(record, "trig_out_delay_ns", *TRIG_OUT_RANGE),
        "trig_in_delay_ns": _require_int_in_range(record, "trig_in_delay_ns", *TRIG_IN_RANGE),
    }


def encode_cal_blob(record: dict[str, Any]) -> bytes:
    """Serialize a calibration record to the exact 156-byte `SZC1` binary blob."""
    norm = validate_calibration_record(record)
    buf = bytearray(CAL_BINARY_LEN)

    buf[0:4] = CAL_MAGIC
    struct.pack_into("<H", buf, 4, norm["schema_version"])
    buf[6] = SOURCE_TO_U8[norm["source"]]
    buf[7] = 0
    struct.pack_into("<h", buf, 8, norm["ant_cable_delay_ns"])
    struct.pack_into("<H", buf, 10, 0)
    struct.pack_into("<i", buf, 12, norm["led_ton_ns"])
    struct.pack_into("<i", buf, 16, norm["led_toff_ns"])
    struct.pack_into("<i", buf, 20, norm["trig_out_delay_ns"])
    struct.pack_into("<i", buf, 24, norm["trig_in_delay_ns"])

    serial_b = _utf8_trunc(norm["unit_serial"], 24)
    buf[28] = len(serial_b)
    buf[29 : 29 + len(serial_b)] = serial_b

    utc_b = _utf8_trunc(norm["measured_utc"], 32)
    buf[53] = len(utc_b)
    buf[54 : 54 + len(utc_b)] = utc_b

    notes_b = _utf8_trunc(norm["notes"], 64)
    buf[86] = len(notes_b)
    buf[87 : 87 + len(notes_b)] = notes_b

    buf[151] = 0
    crc = ieee_crc32(bytes(buf[:152]))
    struct.pack_into("<I", buf, 152, crc)
    return bytes(buf)


def decode_cal_blob(blob: bytes) -> dict[str, Any]:
    """Decode and verify a 156-byte `SZC1` calibration blob."""
    if len(blob) != CAL_BINARY_LEN:
        raise ValueError(f"calibration blob length mismatch: {len(blob)} != {CAL_BINARY_LEN}")
    if blob[0:4] != CAL_MAGIC:
        raise ValueError(f"calibration blob bad magic: {blob[0:4]!r}")
    want_crc = struct.unpack_from("<I", blob, 152)[0]
    got_crc = ieee_crc32(blob[:152])
    if want_crc != got_crc:
        raise ValueError(f"calibration blob CRC mismatch: 0x{got_crc:08x} != 0x{want_crc:08x}")

    schema_version = struct.unpack_from("<H", blob, 4)[0]
    source_u8 = blob[6]
    if source_u8 not in U8_TO_SOURCE:
        raise ValueError(f"calibration blob invalid source: {source_u8}")

    ant_cable = struct.unpack_from("<h", blob, 8)[0]
    led_ton, led_toff, trig_out, trig_in = struct.unpack_from("<iiii", blob, 12)

    def _dec_str(len_offset: int, max_len: int) -> str:
        n = blob[len_offset]
        if n > max_len:
            raise ValueError(f"calibration blob string length {n} > {max_len}")
        return blob[len_offset + 1 : len_offset + 1 + n].decode("utf-8")

    return validate_calibration_record(
        {
            "schema_version": schema_version,
            "source": U8_TO_SOURCE[source_u8],
            "unit_serial": _dec_str(28, 24),
            "measured_utc": _dec_str(53, 32),
            "notes": _dec_str(86, 64),
            "ant_cable_delay_ns": ant_cable,
            "led_ton_ns": led_ton,
            "led_toff_ns": led_toff,
            "trig_out_delay_ns": trig_out,
            "trig_in_delay_ns": trig_in,
        }
    )


def _pack_nvs_key(key: str) -> bytes:
    raw = key.encode("ascii")
    if not (1 <= len(raw) <= 15):
        raise ValueError(f"NVS key/namespace must be 1..15 ASCII bytes: {key!r}")
    return raw + b"\x00" * (16 - len(raw))


def _finalize_nvs_entry_crc(entry: bytearray) -> bytes:
    crc_input = bytes(entry[0:4]) + bytes(entry[8:32])
    struct.pack_into("<I", entry, 4, nvs_crc32(crc_input))
    return bytes(entry)


def build_nvs_partition(
    blob: bytes,
    namespace: str = NVS_NAMESPACE,
    key: str = NVS_KEY,
    size: int = NVS_SIZE,
) -> bytes:
    """Build a valid ESP-IDF NVS v2 partition containing a single namespace + blob.

    Produces a byte-for-byte compatible image for ESP-IDF's `nvs_flash` v2
    reader (`EspNvs::get_blob`). Leaves remaining pages erased (`0xFF`) so
    ESP-IDF has its required spare sector and room for Wi-Fi / runtime entries.
    """
    if size < 3 * NVS_PAGE_SIZE or (size % NVS_PAGE_SIZE) != 0:
        raise ValueError(f"NVS partition size must be a multiple of {NVS_PAGE_SIZE} and >= 0x3000, got 0x{size:x}")
    if not (1 <= len(blob) <= 3800):
        raise ValueError(f"blob size {len(blob)} out of supported single-page NVS range")

    page = bytearray(b"\xff") * NVS_PAGE_SIZE
    bitmap = bytearray(b"\xff") * NVS_BITMAP_SIZE
    entry_num = 0

    # Page 0 header (32 bytes)
    header = bytearray(b"\xff") * NVS_HEADER_SIZE
    struct.pack_into("<I", header, 0, NVS_PAGE_ACTIVE)
    struct.pack_into("<I", header, 4, 0)  # seq_no = 0
    header[8] = NVS_VERSION2
    struct.pack_into("<I", header, 28, nvs_crc32(bytes(header[4:28])))
    page[0:NVS_HEADER_SIZE] = header

    def write_entries(payload: bytes, count: int) -> None:
        nonlocal entry_num
        if entry_num + count > NVS_MAX_ENTRIES:
            raise ValueError("NVS page overflow")
        off = NVS_FIRST_ENTRY_OFFSET + entry_num * NVS_ENTRY_SIZE
        page[off : off + len(payload)] = payload
        for _ in range(count):
            bitnum = entry_num * 2
            bitmap[bitnum // 8] &= ~(1 << (bitnum & 7))  # 0b11 (EMPTY) -> 0b10 (WRITTEN)
            entry_num += 1
        page[NVS_BITMAP_OFFSET : NVS_BITMAP_OFFSET + NVS_BITMAP_SIZE] = bitmap

    ns_index = 1

    # 1. Namespace entry (ns=0, U8, value=ns_index)
    ns_entry = bytearray(b"\xff") * NVS_ENTRY_SIZE
    ns_entry[0] = 0
    ns_entry[1] = NVS_TYPE_U8
    ns_entry[2] = 1
    ns_entry[3] = NVS_CHUNK_ANY
    ns_entry[8:24] = _pack_nvs_key(namespace)
    struct.pack_into("<B", ns_entry, 24, ns_index)
    write_entries(_finalize_nvs_entry_crc(ns_entry), 1)

    # 2. BLOB_DATA entry header + data entries (padded with 0xFF to 32-byte boundary)
    data_entries = (len(blob) + NVS_ENTRY_SIZE - 1) // NVS_ENTRY_SIZE
    blob_data_hdr = bytearray(b"\xff") * NVS_ENTRY_SIZE
    blob_data_hdr[0] = ns_index
    blob_data_hdr[1] = NVS_TYPE_BLOB_DATA
    blob_data_hdr[2] = 1 + data_entries  # span = header + data entries
    blob_data_hdr[3] = 0  # chunk_index = chunk_start (0) + 0
    blob_data_hdr[8:24] = _pack_nvs_key(key)
    struct.pack_into("<H", blob_data_hdr, 24, len(blob))
    struct.pack_into("<I", blob_data_hdr, 28, nvs_crc32(blob))
    write_entries(_finalize_nvs_entry_crc(blob_data_hdr), 1)
    write_entries(blob, data_entries)

    # 3. BLOB_IDX entry
    blob_idx = bytearray(b"\xff") * NVS_ENTRY_SIZE
    blob_idx[0] = ns_index
    blob_idx[1] = NVS_TYPE_BLOB_IDX
    blob_idx[2] = 1
    blob_idx[3] = NVS_CHUNK_ANY
    blob_idx[8:24] = _pack_nvs_key(key)
    struct.pack_into("<I", blob_idx, 24, len(blob))
    blob_idx[28] = 1  # chunk_count
    blob_idx[29] = 0  # chunk_start (VER_0_OFFSET)
    write_entries(_finalize_nvs_entry_crc(blob_idx), 1)

    remaining_pages = (size // NVS_PAGE_SIZE) - 1
    return bytes(page) + (b"\xff" * (remaining_pages * NVS_PAGE_SIZE))


def parse_nvs_partition(image: bytes) -> dict[tuple[str, str], bytes]:
    """Verify and parse blobs out of an ESP-IDF NVS v2 partition image."""
    if len(image) < NVS_PAGE_SIZE or (len(image) % NVS_PAGE_SIZE) != 0:
        raise ValueError(f"invalid NVS image length: {len(image)}")

    namespaces: dict[int, str] = {}
    chunks: dict[tuple[int, str, int], bytes] = {}
    indexes: list[tuple[int, str, int, int, int]] = []

    num_pages = len(image) // NVS_PAGE_SIZE
    for p in range(num_pages):
        page = image[p * NVS_PAGE_SIZE : (p + 1) * NVS_PAGE_SIZE]
        state, seq_no = struct.unpack_from("<II", page, 0)
        if state == NVS_PAGE_EMPTY:
            if page != b"\xff" * NVS_PAGE_SIZE:
                raise ValueError(f"page {p} marked EMPTY but contains non-0xFF bytes")
            continue
        if state not in (NVS_PAGE_ACTIVE, NVS_PAGE_FULL):
            raise ValueError(f"page {p} has unexpected state 0x{state:08x}")
        if page[8] != NVS_VERSION2:
            raise ValueError(f"page {p} has unexpected NVS version 0x{page[8]:02x}")
        want_hdr_crc = struct.unpack_from("<I", page, 28)[0]
        got_hdr_crc = nvs_crc32(page[4:28])
        if want_hdr_crc != got_hdr_crc:
            raise ValueError(f"page {p} header CRC mismatch: 0x{got_hdr_crc:08x} != 0x{want_hdr_crc:08x}")

        bitmap = page[NVS_BITMAP_OFFSET : NVS_BITMAP_OFFSET + NVS_BITMAP_SIZE]

        def entry_state(idx: int) -> int:
            bitnum = idx * 2
            return (bitmap[bitnum // 8] >> (bitnum & 7)) & 0x3

        idx = 0
        while idx < NVS_MAX_ENTRIES:
            st = entry_state(idx)
            if st == 0x3:  # EMPTY
                idx += 1
                continue
            if st == 0x0:  # ERASED
                idx += 1
                continue
            if st != 0x2:  # must be WRITTEN
                raise ValueError(f"page {p} entry {idx} has invalid bitmap state {st}")

            off = NVS_FIRST_ENTRY_OFFSET + idx * NVS_ENTRY_SIZE
            ent = page[off : off + NVS_ENTRY_SIZE]
            ns_id, dtype, span, chunk_idx, want_crc = struct.unpack_from("<BBBBI", ent, 0)
            got_crc = nvs_crc32(ent[0:4] + ent[8:32])
            if want_crc != got_crc:
                raise ValueError(f"page {p} entry {idx} CRC mismatch")
            if span < 1 or idx + span > NVS_MAX_ENTRIES:
                raise ValueError(f"page {p} entry {idx} invalid span {span}")
            for s in range(1, span):
                if entry_state(idx + s) != 0x2:
                    raise ValueError(f"page {p} entry {idx}+{s} not marked WRITTEN")

            raw_key = ent[8:24]
            nul = raw_key.find(0)
            if nul <= 0:
                raise ValueError(f"page {p} entry {idx} invalid NVS key")
            key_str = raw_key[:nul].decode("ascii")

            if ns_id == 0 and dtype == NVS_TYPE_U8:
                namespaces[ent[24]] = key_str
            elif dtype == NVS_TYPE_BLOB_DATA:
                data_len = struct.unpack_from("<H", ent, 24)[0]
                want_data_crc = struct.unpack_from("<I", ent, 28)[0]
                data_start = NVS_FIRST_ENTRY_OFFSET + (idx + 1) * NVS_ENTRY_SIZE
                data_bytes = page[data_start : data_start + data_len]
                got_data_crc = nvs_crc32(data_bytes)
                if want_data_crc != got_data_crc:
                    raise ValueError(f"page {p} entry {idx} BLOB_DATA CRC mismatch")
                chunks[(ns_id, key_str, chunk_idx)] = data_bytes
            elif dtype == NVS_TYPE_BLOB_IDX:
                total_len = struct.unpack_from("<I", ent, 24)[0]
                chunk_count = ent[28]
                chunk_start = ent[29]
                indexes.append((ns_id, key_str, total_len, chunk_count, chunk_start))

            idx += span

    out: dict[tuple[str, str], bytes] = {}
    for ns_id, key_str, total_len, chunk_count, chunk_start in indexes:
        if ns_id not in namespaces:
            raise ValueError(f"orphan BLOB_IDX for unknown namespace id {ns_id}")
        assembled = bytearray()
        for i in range(chunk_count):
            ck = (ns_id, key_str, chunk_start + i)
            if ck not in chunks:
                raise ValueError(f"missing BLOB_DATA chunk {ck}")
            assembled.extend(chunks[ck])
        if len(assembled) != total_len:
            raise ValueError(f"reassembled blob len {len(assembled)} != {total_len}")
        out[(namespaces[ns_id], key_str)] = bytes(assembled)
    return out


def normalize_mac(mac: str) -> str:
    m = MAC_RE.search(mac.strip())
    if not m:
        raise ValueError(f"could not parse MAC address from {mac!r}")
    return m.group(1).replace("-", ":").lower()


def lookup_serial_by_mac(mac: str, ledger_path: Path) -> str:
    want = normalize_mac(mac)
    if not ledger_path.is_file():
        raise FileNotFoundError(f"device ledger not found: {ledger_path}")
    with ledger_path.open("r", encoding="utf-8", newline="") as f:
        reader = csv.DictReader(f)
        for row in reader:
            row_mac = (row.get("mac") or "").strip()
            if not row_mac:
                continue
            try:
                if normalize_mac(row_mac) == want:
                    serial = (row.get("serial") or "").strip()
                    if serial:
                        return serial
            except ValueError:
                continue
    raise KeyError(f"MAC {want} not found in {ledger_path}")


def resolve_calibration_file(
    calibration_arg: str | None,
    serial_arg: str | None,
    mac: str | None,
    ledger_path: Path,
    cal_dir: Path,
) -> tuple[Path, str | None]:
    """Return `(calibration_json_path, resolved_serial)`."""
    if calibration_arg:
        p = Path(calibration_arg)
        if not p.is_file():
            raise FileNotFoundError(f"calibration file not found: {p}")
        return p, serial_arg

    serial = serial_arg
    if not serial:
        if not mac:
            raise ValueError("need --calibration, --serial, or a connected device MAC to look up calibration")
        serial = lookup_serial_by_mac(mac, ledger_path)

    p = cal_dir / f"{serial}.json"
    if not p.is_file():
        raise FileNotFoundError(f"calibration record for {serial} not found: {p}")
    return p, serial


def patch_merged_image(
    merged: bytes,
    nvs_image: bytes,
    nvs_offset: int = NVS_OFFSET,
) -> bytes:
    """Embed `nvs_image` into the erased NVS region of a merged full-flash binary."""
    if len(merged) < nvs_offset + len(nvs_image):
        raise ValueError(
            f"merged image too small ({len(merged)} bytes) to contain NVS at 0x{nvs_offset:x}+0x{len(nvs_image):x}"
        )
    if len(merged) <= BOOTLOADER_OFFSET or merged[BOOTLOADER_OFFSET] != ESP_IMAGE_MAGIC:
        raise ValueError("merged image does not contain an ESP32 bootloader at 0x1000")
    existing_nvs = merged[nvs_offset : nvs_offset + len(nvs_image)]
    if existing_nvs != b"\xff" * len(nvs_image):
        raise ValueError(
            f"merged image already has non-0xFF data in NVS region 0x{nvs_offset:x}..0x{nvs_offset + len(nvs_image):x}"
        )
    out = bytearray(merged)
    out[nvs_offset : nvs_offset + len(nvs_image)] = nvs_image
    return bytes(out)


def find_esptool_cmd() -> list[str]:
    for name in ("esptool.py", "esptool"):
        found = shutil.which(name)
        if found:
            return [found]
    return [sys.executable, "-m", "esptool"]


def read_device_mac(flasher: str, port: str | None) -> str:
    """Query the attached ESP32-S2's factory MAC address."""
    if flasher == "esptool":
        cmd = find_esptool_cmd() + ["--chip", "esp32s2"]
        if port:
            cmd += ["-p", port]
        cmd += ["--before", "no_reset", "--after", "no_reset", "read_mac"]
    elif flasher == "espflash":
        cmd = ["espflash", "board-info", "--chip", "esp32s2"]
        if port:
            cmd += ["-p", port]
    else:
        raise ValueError(f"unsupported flasher: {flasher}")

    proc = subprocess.run(cmd, capture_output=True, text=True)
    combined = proc.stdout + "\n" + proc.stderr
    if proc.returncode != 0:
        raise RuntimeError(f"failed to read device MAC ({' '.join(cmd)}):\n{combined.strip()}")
    for line in combined.splitlines():
        if "mac" in line.lower():
            m = MAC_RE.search(line)
            if m:
                return normalize_mac(m.group(1))
    m = MAC_RE.search(combined)
    if m:
        return normalize_mac(m.group(1))
    raise RuntimeError(f"could not find MAC address in {flasher} output:\n{combined.strip()}")


def build_flash_commands(
    flasher: str,
    port: str | None,
    baud: int | None,
    after: str,
    segments: list[tuple[int, Path]],
) -> list[list[str]]:
    """Build concrete flasher command(s) for `(offset, path)` segments."""
    if flasher == "esptool":
        cmd = find_esptool_cmd() + ["--chip", "esp32s2"]
        if port:
            cmd += ["-p", port]
        if baud is not None:
            cmd += ["-b", str(baud)]
        cmd += ["--before", "no_reset", "--after", after, "write_flash"]
        for off, path in segments:
            cmd += [f"0x{off:x}", str(path)]
        return [cmd]
    if flasher == "espflash":
        cmds: list[list[str]] = []
        for off, path in segments:
            cmd = ["espflash", "write-bin", "--chip", "esp32s2"]
            if port:
                cmd += ["-p", port]
            if baud is not None:
                cmd += ["-b", str(baud)]
            cmd += [f"0x{off:x}", str(path)]
            cmds.append(cmd)
        return cmds
    raise ValueError(f"unsupported flasher: {flasher}")


def print_cal_summary(path: Path, norm: dict[str, Any]) -> None:
    print(f"Calibration file   : {path}")
    print(f"  unit_serial      : {norm['unit_serial'] or '(unset)'}")
    print(f"  source           : {norm['source']}")
    print(f"  ant_cable_delay  : {norm['ant_cable_delay_ns']} ns")
    print(f"  led_ton / toff   : {norm['led_ton_ns']} / {norm['led_toff_ns']} ns")
    print(f"  trig_out / in    : {norm['trig_out_delay_ns']} / {norm['trig_in_delay_ns']} ns")


def build_parser() -> argparse.ArgumentParser:
    root = repo_root()
    p = argparse.ArgumentParser(
        description="Flash StratumZero firmware and per-unit NVS calibration over USB.",
    )
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--full-flash", metavar="MERGED_BIN", help="Full merged flash image (written at 0x0 with per-unit NVS patched into 0x9000)")
    mode.add_argument("--app", metavar="APP_BIN", help="App-only image (written at 0x10000; NVS untouched unless --write-nvs is also set)")
    mode.add_argument("--nvs-only", action="store_true", help="Write ONLY the generated per-unit NVS calibration partition at 0x9000")

    p.add_argument("--write-nvs", action="store_true", help="Also write the per-unit NVS calibration partition at 0x9000 (implied by --full-flash, --nvs-only, --emit-nvs, --emit-merged)")
    p.add_argument("--serial", help="Unit serial (e.g. SZ-A-0001) -> devices/calibration/<serial>.json")
    p.add_argument("--calibration", metavar="JSON", help="Explicit per-unit calibration JSON file")
    p.add_argument("--mac", help="Override device MAC address for ledger lookup (skips USB MAC query)")
    p.add_argument("--ledger", default=str(root / "devices" / "ledger.csv"), help="Path to devices/ledger.csv")
    p.add_argument("--cal-dir", default=str(root / "devices" / "calibration"), help="Path to devices/calibration/ directory")

    p.add_argument("--emit-nvs", metavar="OUT_BIN", help="Write generated 16 KiB NVS binary to this path and exit without flashing")
    p.add_argument("--emit-merged", metavar="OUT_BIN", help="With --full-flash, write calibration-patched merged image to this path and exit without flashing")
    p.add_argument("--dry-run", action="store_true", help="Generate/verify images and print flash commands without executing them")

    p.add_argument("-p", "--port", help="Serial port (e.g. /dev/ttyACM0 or /dev/cu.usbmodem*)")
    p.add_argument("-b", "--baud", type=int, help="Flash baud rate")
    p.add_argument("--flasher", choices=["esptool", "espflash"], default="esptool", help="USB flash backend (default: esptool, recommended for ESP32-S2 USB-OTG ROM)")
    p.add_argument("--after", choices=["no_reset", "hard_reset"], help="esptool --after behavior (default: no_reset for --full-flash, hard_reset otherwise)")
    return p


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    offline = bool(args.emit_nvs or args.emit_merged)
    if args.emit_merged and not args.full_flash:
        parser.error("--emit-merged requires --full-flash <merged.bin>")
    if not (args.full_flash or args.app or args.nvs_only or args.emit_nvs):
        parser.error("specify one of --full-flash, --app, --nvs-only, or --emit-nvs")

    needs_nvs = bool(args.full_flash or args.nvs_only or args.write_nvs or args.emit_nvs or args.emit_merged)

    nvs_bytes: bytes | None = None
    if needs_nvs:
        mac = args.mac
        if not args.calibration and not args.serial and not mac:
            if offline or args.dry_run:
                parser.error("offline / --dry-run mode needs --serial, --calibration, or --mac")
            print("Reading ESP32-S2 MAC address over USB...")
            mac = read_device_mac(args.flasher, args.port)
            print(f"Detected MAC       : {mac}")

        cal_path, resolved_serial = resolve_calibration_file(
            args.calibration,
            args.serial,
            mac,
            Path(args.ledger),
            Path(args.cal_dir),
        )
        raw_doc = json.loads(cal_path.read_text(encoding="utf-8"))
        if resolved_serial and not raw_doc.get("unit_serial"):
            raw_doc["unit_serial"] = resolved_serial
        norm = validate_calibration_record(raw_doc)
        blob = encode_cal_blob(norm)
        nvs_bytes = build_nvs_partition(blob)
        # Self-verify generated NVS partition + embedded calibration blob
        parsed = parse_nvs_partition(nvs_bytes)
        if parsed.get((NVS_NAMESPACE, NVS_KEY)) != blob:
            raise RuntimeError("internal error: generated NVS partition failed self-verification")
        if decode_cal_blob(parsed[(NVS_NAMESPACE, NVS_KEY)]) != norm:
            raise RuntimeError("internal error: calibration blob round-trip mismatch")
        print_cal_summary(cal_path, norm)

    if args.emit_nvs:
        assert nvs_bytes is not None
        out = Path(args.emit_nvs)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(nvs_bytes)
        print(f"Wrote verified {len(nvs_bytes)}-byte NVS v2 partition to {out}")

    if args.emit_merged:
        assert nvs_bytes is not None and args.full_flash
        merged_in = Path(args.full_flash).read_bytes()
        patched = patch_merged_image(merged_in, nvs_bytes)
        out = Path(args.emit_merged)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(patched)
        print(f"Wrote calibration-patched merged image ({len(patched)} bytes) to {out}")

    if offline:
        return 0

    after = args.after or ("no_reset" if args.full_flash else "hard_reset")

    with tempfile.TemporaryDirectory(prefix="sz-flash-") as tmp:
        tmp_dir = Path(tmp)
        segments: list[tuple[int, Path]] = []

        if args.full_flash:
            assert nvs_bytes is not None
            merged_path = Path(args.full_flash)
            if not merged_path.is_file():
                raise FileNotFoundError(f"merged image not found: {merged_path}")
            patched = patch_merged_image(merged_path.read_bytes(), nvs_bytes)
            patched_path = tmp_dir / "merged-with-cal.bin"
            patched_path.write_bytes(patched)
            segments.append((0x0, patched_path))
        elif args.nvs_only:
            assert nvs_bytes is not None
            nvs_path = tmp_dir / "nvs-cal.bin"
            nvs_path.write_bytes(nvs_bytes)
            segments.append((NVS_OFFSET, nvs_path))
        elif args.app:
            app_path = Path(args.app)
            if not app_path.is_file():
                raise FileNotFoundError(f"app image not found: {app_path}")
            app_bytes = app_path.read_bytes()
            if len(app_bytes) < 64 or app_bytes[0] != ESP_IMAGE_MAGIC:
                raise ValueError(f"{app_path} does not look like an ESP32 app image (missing 0xE9 header)")
            if nvs_bytes is not None:
                nvs_path = tmp_dir / "nvs-cal.bin"
                nvs_path.write_bytes(nvs_bytes)
                segments.append((NVS_OFFSET, nvs_path))
            segments.append((APP_OFFSET, app_path))

        cmds = build_flash_commands(args.flasher, args.port, args.baud, after, segments)
        for cmd in cmds:
            print("Flash command:", " ".join(shlex.quote(c) for c in cmd))
            if not args.dry_run:
                proc = subprocess.run(cmd)
                if proc.returncode != 0:
                    return proc.returncode

    if args.dry_run:
        print("Dry run complete (no hardware written).")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, KeyError, FileNotFoundError, RuntimeError) as exc:
        print(f"flash_device.py: {exc}", file=sys.stderr)
        raise SystemExit(1)
