#!/usr/bin/env bash
# Build the emulator image: ESP32-S3 target (esp-emu has no ESP32-S2 model),
# simulated board (--features sim), Wi-Fi credentials matching the emulator's
# built-in soft AP. Output: build/gcal-emu-esp32s3-merged.bin (+ .elf).
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$FW_DIR/device"
MCU=esp32s3 GCAL_WIFI_SSID="${GCAL_EMU_SSID:-myssid}" GCAL_WIFI_PASS="${GCAL_EMU_PASS:-mypassword}" \
  cargo build --release --target xtensa-esp32s3-espidf --features sim
out=target/xtensa-esp32s3-espidf/release
mkdir -p "$GCAL_BUILD_DIR"
espflash save-image --chip esp32s3 --merge --flash-size 4mb --partition-table partitions_4mb.csv \
  --bootloader "$out/bootloader.bin" "$out/gcal-device" "$GCAL_BUILD_DIR/gcal-emu-esp32s3-merged.bin"
cp "$out/gcal-device" "$GCAL_BUILD_DIR/gcal-emu-esp32s3.elf"
ls -la "$GCAL_BUILD_DIR"/gcal-emu-*
