#!/usr/bin/env python3
"""Unit tests for tools/flash_device.py (SZC1 blob + ESP-IDF NVS v2 generator)."""

from __future__ import annotations

import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import flash_device as fd  # noqa: E402


class TestCalBlob(unittest.TestCase):
    def test_golden_vector_matches_rust_core(self) -> None:
        # Exact same record as firmware/core/src/cal.rs::tests::binary_roundtrip_and_crc_detection
        record = {
            "schema_version": 1,
            "source": "measured",
            "unit_serial": "SZ-A-0003",
            "measured_utc": "2026-12-24T16:00:00Z",
            "notes": "bench scope + photodiode",
            "ant_cable_delay_ns": -42,
            "led_ton_ns": 91,
            "led_toff_ns": 176,
            "trig_out_delay_ns": 18,
            "trig_in_delay_ns": 690,
        }
        blob = fd.encode_cal_blob(record)
        self.assertEqual(len(blob), fd.CAL_BINARY_LEN)
        self.assertEqual(blob[0:4], b"SZC1")
        self.assertEqual(blob[152:156], bytes.fromhex("d4327034"))
        self.assertEqual(fd.decode_cal_blob(blob), record)

    def test_sz_a_0001_record_roundtrip(self) -> None:
        p = fd.repo_root() / "devices" / "calibration" / "SZ-A-0001.json"
        raw = json.loads(p.read_text(encoding="utf-8"))
        blob = fd.encode_cal_blob(raw)
        self.assertEqual(len(blob), 156)
        self.assertEqual(fd.decode_cal_blob(blob), raw)

    def test_corrupt_blob_rejected(self) -> None:
        p = fd.repo_root() / "devices" / "calibration" / "SZ-A-0001.json"
        blob = bytearray(fd.encode_cal_blob(json.loads(p.read_text(encoding="utf-8"))))
        bad_crc = bytearray(blob)
        bad_crc[14] ^= 0x01
        with self.assertRaises(ValueError):
            fd.decode_cal_blob(bytes(bad_crc))

        bad_magic = bytearray(blob)
        bad_magic[0] = ord("X")
        with self.assertRaises(ValueError):
            fd.decode_cal_blob(bytes(bad_magic))

    def test_validation_rejects_bad_inputs(self) -> None:
        base = {
            "schema_version": 1,
            "source": "measured",
            "ant_cable_delay_ns": 35,
            "led_ton_ns": 87,
            "led_toff_ns": 182,
            "trig_out_delay_ns": 20,
            "trig_in_delay_ns": 705,
        }
        for field, bad_val in [
            ("schema_version", 2),
            ("source", "guessed"),
            ("ant_cable_delay_ns", 20_000),
            ("led_ton_ns", -6_000),
            ("led_toff_ns", 14_000),
            ("trig_out_delay_ns", 15_000),
            ("trig_in_delay_ns", 60_000),
            ("ant_cable_delay_ns", True),
            ("led_ton_ns", "87"),
        ]:
            rec = dict(base)
            rec[field] = bad_val
            with self.assertRaises(ValueError, msg=f"{field}={bad_val!r}"):
                fd.encode_cal_blob(rec)

    def test_utf8_truncation_respects_char_boundary(self) -> None:
        # 23 ASCII bytes + 2-byte UTF-8 char 'µ' (0xC2 0xB5) -> must truncate to 23 bytes, not split 'µ'
        rec = {
            "schema_version": 1,
            "source": "measured",
            "unit_serial": "A" * 23 + "µ",
            "ant_cable_delay_ns": 0,
            "led_ton_ns": 0,
            "led_toff_ns": 0,
            "trig_out_delay_ns": 0,
            "trig_in_delay_ns": 0,
        }
        blob = fd.encode_cal_blob(rec)
        decoded = fd.decode_cal_blob(blob)
        self.assertEqual(decoded["unit_serial"], "A" * 23)


class TestNvsV2Generator(unittest.TestCase):
    def test_nvs_v2_layout_and_roundtrip(self) -> None:
        p = fd.repo_root() / "devices" / "calibration" / "SZ-A-0001.json"
        rec = json.loads(p.read_text(encoding="utf-8"))
        blob = fd.encode_cal_blob(rec)
        nvs = fd.build_nvs_partition(blob)

        self.assertEqual(len(nvs), fd.NVS_SIZE)
        # Page 0 header checks
        state, seq_no = struct.unpack_from("<II", nvs, 0)
        self.assertEqual(state, fd.NVS_PAGE_ACTIVE)
        self.assertEqual(seq_no, 0)
        self.assertEqual(nvs[8], fd.NVS_VERSION2)
        self.assertEqual(nvs[9:28], b"\xff" * 19)
        hdr_crc = struct.unpack_from("<I", nvs, 28)[0]
        self.assertEqual(hdr_crc, fd.nvs_crc32(nvs[4:28]))

        # Entry state bitmap: 8 written entries (0..7) -> 2 bytes of 0b10101010 (0xAA), rest 0xFF
        bitmap = nvs[32:64]
        self.assertEqual(bitmap[0], 0xAA)
        self.assertEqual(bitmap[1], 0xAA)
        self.assertEqual(bitmap[2:], b"\xff" * 30)

        # Entry 0: namespace "sz_cal" -> index 1
        e0 = nvs[64:96]
        self.assertEqual(e0[0:4], bytes([0, fd.NVS_TYPE_U8, 1, 0xFF]))
        self.assertEqual(e0[8:24], b"sz_cal" + b"\x00" * 10)
        self.assertEqual(e0[24], 1)
        self.assertEqual(e0[25:32], b"\xff" * 7)

        # Entry 1: BLOB_DATA "cal_v1", span=6 (1 header + 5 data entries), chunk=0
        e1 = nvs[96:128]
        self.assertEqual(e1[0:4], bytes([1, fd.NVS_TYPE_BLOB_DATA, 6, 0]))
        self.assertEqual(e1[8:24], b"cal_v1" + b"\x00" * 10)
        self.assertEqual(struct.unpack_from("<H", e1, 24)[0], 156)
        self.assertEqual(e1[26:28], b"\xff\xff")
        self.assertEqual(struct.unpack_from("<I", e1, 28)[0], fd.nvs_crc32(blob))

        # Entries 2..6: blob bytes + 4 bytes 0xFF tail padding
        self.assertEqual(nvs[128 : 128 + 156], blob)
        self.assertEqual(nvs[128 + 156 : 128 + 160], b"\xff" * 4)

        # Entry 7: BLOB_IDX "cal_v1"
        e7 = nvs[64 + 7 * 32 : 64 + 8 * 32]
        self.assertEqual(e7[0:4], bytes([1, fd.NVS_TYPE_BLOB_IDX, 1, 0xFF]))
        self.assertEqual(e7[8:24], b"cal_v1" + b"\x00" * 10)
        self.assertEqual(struct.unpack_from("<I", e7, 24)[0], 156)
        self.assertEqual(e7[28], 1)  # chunk_count
        self.assertEqual(e7[29], 0)  # chunk_start (VER_0_OFFSET)
        self.assertEqual(e7[30:32], b"\xff\xff")

        # Pages 1..3 completely erased (0xFF)
        self.assertEqual(nvs[4096:], b"\xff" * (3 * 4096))

        # Full parser verification
        parsed = fd.parse_nvs_partition(nvs)
        self.assertEqual(parsed, {("sz_cal", "cal_v1"): blob})
        self.assertEqual(fd.decode_cal_blob(parsed[("sz_cal", "cal_v1")]), rec)

    def test_nvs_parser_catches_corruption(self) -> None:
        blob = fd.encode_cal_blob(
            {
                "schema_version": 1,
                "source": "measured",
                "ant_cable_delay_ns": 35,
                "led_ton_ns": 87,
                "led_toff_ns": 182,
                "trig_out_delay_ns": 20,
                "trig_in_delay_ns": 705,
            }
        )
        nvs = fd.build_nvs_partition(blob)

        # Corrupt page header
        bad_hdr = bytearray(nvs)
        bad_hdr[8] ^= 0x01
        with self.assertRaises(ValueError):
            fd.parse_nvs_partition(bytes(bad_hdr))

        # Corrupt blob data payload
        bad_data = bytearray(nvs)
        bad_data[140] ^= 0x80
        with self.assertRaises(ValueError):
            fd.parse_nvs_partition(bytes(bad_data))

        # Corrupt empty page 1
        bad_empty = bytearray(nvs)
        bad_empty[4096 + 12] = 0x00
        with self.assertRaises(ValueError):
            fd.parse_nvs_partition(bytes(bad_empty))


class TestLedgerAndCli(unittest.TestCase):
    def test_mac_lookup_in_ledger(self) -> None:
        ledger = fd.repo_root() / "devices" / "ledger.csv"
        self.assertEqual(fd.normalize_mac("E8-3D-C1-42-35-80"), "e8:3d:c1:42:35:80")
        self.assertEqual(fd.lookup_serial_by_mac("E8:3D:C1:42:35:80", ledger), "SZ-A-0001")
        with self.assertRaises(KeyError):
            fd.lookup_serial_by_mac("00:11:22:33:44:55", ledger)

    def test_patch_merged_image_and_cli_emit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            # Fake merged image: 0xFF padding, 0xE9 bootloader at 0x1000, app at 0x10000
            merged = bytearray(b"\xff") * 0x12000
            merged[fd.BOOTLOADER_OFFSET] = fd.ESP_IMAGE_MAGIC
            merged[fd.APP_OFFSET] = fd.ESP_IMAGE_MAGIC
            merged_path = tmp_dir / "merged.bin"
            merged_path.write_bytes(merged)

            nvs_out = tmp_dir / "nvs.bin"
            merged_out = tmp_dir / "merged-cal.bin"

            rc = fd.main(
                [
                    "--mac",
                    "E8:3D:C1:42:35:80",
                    "--full-flash",
                    str(merged_path),
                    "--emit-nvs",
                    str(nvs_out),
                    "--emit-merged",
                    str(merged_out),
                ]
            )
            self.assertEqual(rc, 0)

            nvs_bytes = nvs_out.read_bytes()
            patched_bytes = merged_out.read_bytes()
            self.assertEqual(len(nvs_bytes), fd.NVS_SIZE)
            self.assertEqual(patched_bytes[fd.NVS_OFFSET : fd.NVS_OFFSET + fd.NVS_SIZE], nvs_bytes)
            self.assertEqual(patched_bytes[fd.APP_OFFSET], fd.ESP_IMAGE_MAGIC)

            # Re-patching an already-patched merged image must fail safely
            with self.assertRaises(ValueError):
                fd.patch_merged_image(patched_bytes, nvs_bytes)

    def test_app_dry_run_respects_write_nvs_flag(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            app_path = Path(tmp) / "app.bin"
            app_bytes = bytearray(128)
            app_bytes[0] = fd.ESP_IMAGE_MAGIC
            app_path.write_bytes(app_bytes)

            # App-only without --write-nvs does not require serial/MAC
            self.assertEqual(fd.main(["--app", str(app_path), "--dry-run"]), 0)
            # App with --write-nvs and --serial succeeds in dry-run
            self.assertEqual(fd.main(["--app", str(app_path), "--write-nvs", "--serial", "SZ-A-0001", "--dry-run"]), 0)


if __name__ == "__main__":
    unittest.main()
