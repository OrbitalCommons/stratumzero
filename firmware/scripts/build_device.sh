#!/usr/bin/env bash
# Cross-compile the ESP32-S2 firmware and write flashable images to build/.
# Does NOT flash. Bitstream: $SZ_BITSTREAM or ../gateware/build/top.bin,
# else an empty placeholder (pass --require-bitstream to fail instead).
# SZ_FEATURES adds cargo features (SZ_FEATURES=bench embeds gateware/build-bench/top.bin).
set -euo pipefail
. "$(dirname "$0")/env.sh"
feat=()
[ "${1:-}" = "--require-bitstream" ] && feat=(--features require-bitstream)
# extra cargo features, e.g. SZ_FEATURES=bench for a partially populated board
[ -n "${SZ_FEATURES:-}" ] && feat+=(--features "$SZ_FEATURES")
cd "$FW_DIR/device"
# sdkconfig.defaults names the partition table by a path relative to esp-idf-sys's build
# directory. Newer cargo nests that directory one level deeper, where the same path lands
# in target/, so keep a copy there too.
mkdir -p target && cp partitions_4mb.csv target/partitions_4mb.csv
MCU=esp32s2 cargo build --release --target xtensa-esp32s2-espidf "${feat[@]}"
out=target/xtensa-esp32s2-espidf/release
mkdir -p "$SZ_BUILD_DIR"
# app image (for OTA / espflash write-bin at the ota_0 offset) and a merged full-flash image
espflash save-image --chip esp32s2 --flash-size 4mb --partition-table partitions_4mb.csv \
  --bootloader "$out/bootloader.bin" "$out/stratumzero-device" "$SZ_BUILD_DIR/stratumzero-esp32s2-app.bin"
espflash save-image --chip esp32s2 --merge --flash-size 4mb --partition-table partitions_4mb.csv \
  --bootloader "$out/bootloader.bin" "$out/stratumzero-device" "$SZ_BUILD_DIR/stratumzero-esp32s2-merged.bin"
cp "$out/stratumzero-device" "$SZ_BUILD_DIR/stratumzero-esp32s2.elf"
ls -la "$SZ_BUILD_DIR"
echo "Flash (NOT run by this script):"
echo "  espflash flash --chip esp32s2 --flash-size 4mb --partition-table device/partitions_4mb.csv --bootloader device/$out/bootloader.bin device/$out/stratumzero-device --monitor"
