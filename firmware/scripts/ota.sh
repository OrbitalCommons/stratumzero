#!/usr/bin/env bash
# Over-the-air update: push build/stratumzero-esp32s2-app.bin (or $2) to a running
# device and wait for it to come back on the new image. Usage: scripts/ota.sh HOST [IMAGE]
set -euo pipefail
host=${1:?usage: ota.sh HOST [IMAGE]}
img=${2:-"$(cd "$(dirname "$0")/.." && pwd)/build/stratumzero-esp32s2-app.bin"}
before=$(curl -fsS -m 5 "http://$host/api/ota") || { echo "no /api/ota on $host (pre-OTA firmware? flash once over USB)"; exit 1; }
echo "before: $before"
echo "uploading $(wc -c < "$img") bytes from $img"
curl -fsS -m 300 -H 'Content-Type: application/octet-stream' --data-binary @"$img" "http://$host/api/ota"
echo
echo "waiting for reboot..."
sleep 2   # the device answers, then shuts down; don't catch the old image
for _ in $(seq 1 60); do
  if after=$(curl -fsS -m 1 "http://$host/api/ota" 2>/dev/null); then
    echo "after:  $after"
    exit 0
  fi
  sleep 1
done
echo "device did not come back within 60 s; it rolls back to the previous image if the new one never reaches the network"
exit 1
