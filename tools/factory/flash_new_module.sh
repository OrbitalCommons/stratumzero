#!/usr/bin/env bash
# Flash one blank Affogato module on the programming carrier and log its MAC address.
#   tools/factory/flash_new_module.sh <full-flash image> [log.csv]
# Before running: module on the programming carrier, SW1 = BOOT, tap RESET, USB plugged in.
# Afterwards: SW1 = RUN, tap RESET. The module then starts its own access point,
# StratumZero-XXXXXX (the last six digits of the MAC plus one), password "stratumzero".
# Writes the whole flash from 0x0, so it erases any saved settings. Needs uv (for esptool).
set -euo pipefail
image="${1:?usage: flash_new_module.sh <full-flash image> [log.csv]}"
log="${2:-$(dirname "$image")/flashed.csv}"
[ "$(stat -f %z "$image" 2>/dev/null || stat -c %s "$image")" = 4194304 ] || { echo "not a 4 MB full-flash image: $image" >&2; exit 1; }
esptool() { uvx --quiet esptool@5.7.0 "$@"; }

printf 'waiting for the module on USB (SW1 = BOOT, tap RESET)'
port=""
for _ in $(seq 120); do
  port=$(ls /dev/cu.usbmodem* 2>/dev/null | head -n 1 || true)
  [ -n "$port" ] && break
  printf '.'; sleep 1
done
echo
[ -n "$port" ] || { echo "no /dev/cu.usbmodem* port appeared in 2 minutes" >&2; exit 1; }
echo "port: $port"

mac=$(esptool --chip esp32s2 -p "$port" --before no-reset --after no-reset read-mac | sed -n 's/^MAC: *//p' | head -n 1)
[[ "$mac" =~ ^([0-9a-f]{2}:){5}[0-9a-f]{2}$ ]] || { echo "could not read the MAC address (is the module in BOOT mode?)" >&2; exit 1; }
echo "MAC: $mac"
if [ -f "$log" ] && grep -q ",$mac,.*,ok$" "$log"; then echo "note: $mac is already in $log as flashed"; fi

if esptool --chip esp32s2 -p "$port" --before no-reset --after no-reset write-flash 0x0 "$image"; then result=ok; else result=FAILED; fi
[ -f "$log" ] || echo "flashed_utc,mac,image,result" > "$log"
echo "$(date -u +%Y-%m-%dT%H:%M:%SZ),$mac,$(basename "$image"),$result" >> "$log"
[ "$result" = ok ] || { echo "flash FAILED for $mac" >&2; exit 1; }
ap=$(printf '%06X' $(( (16#$(echo "$mac" | tr -d : | cut -c7-12) + 1) & 0xFFFFFF )))
echo "done: $mac flashed and verified. Now SW1 = RUN, tap RESET. Its access point will be StratumZero-$ap."
