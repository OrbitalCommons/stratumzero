#!/usr/bin/env bash
# Run the emulator image in Espressif esp-emu with user-mode networking.
# The firmware joins the emulator's soft AP (myssid/mypassword) as a station;
# host ports forward to the device: HTTP 80 -> $SZ_EMU_HTTP_PORT, NTP 123 -> $SZ_EMU_NTP_PORT.
#   scripts/emu_run.sh [--timeout 300s] [extra esp-emu args]
set -euo pipefail
. "$(dirname "$0")/env.sh"
img="$SZ_BUILD_DIR/stratumzero-emu-esp32s3-merged.bin"
[ -f "$img" ] || { echo "missing $img: run scripts/emu_build.sh"; exit 1; }
# work on a copy so emulated NVS writes never touch the build artefact
work=$(mktemp -t stratumzero-emu-XXXX.bin); cp "$img" "$work"; trap 'rm -f "$work"' EXIT
exec esp-emu --chip esp32s3 --firmware "$work" --elf "$SZ_BUILD_DIR/stratumzero-emu-esp32s3.elf" \
  --net "user,hostfwd=tcp::${SZ_EMU_HTTP_PORT}-:80,hostfwd=udp::${SZ_EMU_NTP_PORT}-:123" \
  --wifi-ssid "${SZ_EMU_SSID:-myssid}" --wifi-password "${SZ_EMU_PASS:-mypassword}" \
  --console uart0 "$@"
