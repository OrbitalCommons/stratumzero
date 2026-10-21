#!/usr/bin/env bash
# Build the emulator image: ESP32-S3 target (esp-emu has no ESP32-S2 model),
# simulated board (--features sim), Wi-Fi credentials matching the emulator's
# built-in soft AP. Output: build/stratumzero-emu-esp32s3-merged.bin (+ .elf).
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$FW_DIR/device"
MCU=esp32s3 SZ_WIFI_SSID="${SZ_EMU_SSID:-myssid}" SZ_WIFI_PASS="${SZ_EMU_PASS:-mypassword}" \
  cargo build --release --target xtensa-esp32s3-espidf --features sim
out=target/xtensa-esp32s3-espidf/release
mkdir -p "$SZ_BUILD_DIR"
espflash save-image --chip esp32s3 --merge --flash-size 4mb --partition-table partitions_4mb.csv \
  --bootloader "$out/bootloader.bin" "$out/stratumzero-device" "$SZ_BUILD_DIR/stratumzero-emu-esp32s3-merged.bin"
cp "$out/stratumzero-device" "$SZ_BUILD_DIR/stratumzero-emu-esp32s3.elf"
ls -la "$SZ_BUILD_DIR"/stratumzero-emu-*
