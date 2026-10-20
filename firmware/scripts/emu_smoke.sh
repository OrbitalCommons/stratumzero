#!/usr/bin/env bash
# Automated emulator smoke test: boot the firmware in esp-emu, wait for the
# web server through the slirp forward, run scripts/smoke_test.py against it
# (HTTP API, long-poll, SSE, trigger scheduling, sessions, NTP over UDP).
set -euo pipefail
. "$(dirname "$0")/env.sh"
log="$GCAL_BUILD_DIR/emu-smoke.log"
"$FW_DIR/scripts/emu_run.sh" --timeout "${GCAL_EMU_TIMEOUT:-400s}" >"$log" 2>&1 &
emu=$!
trap 'kill $emu 2>/dev/null || true; wait $emu 2>/dev/null || true' EXIT
for i in $(seq 1 180); do
  if curl -s -m 2 -o /dev/null "http://127.0.0.1:${GCAL_EMU_HTTP_PORT}/api/time"; then break; fi
  kill -0 $emu 2>/dev/null || { echo "emulator exited:"; tail -40 "$log"; exit 1; }
  sleep 1
done
echo "device HTTP reachable after ${i}s (emulator log: $log)"
# the emulated board has no wall clock (sim epoch = build time), so no host-clock comparison
python3 "$FW_DIR/scripts/smoke_test.py" --base "http://127.0.0.1:${GCAL_EMU_HTTP_PORT}" \
  --ntp "127.0.0.1:${GCAL_EMU_NTP_PORT}" --run-timeout 240 "$@"
echo "device /api/system: $(curl -s -m 3 "http://127.0.0.1:${GCAL_EMU_HTTP_PORT}/api/system")"
grep -E "heap free|gcal_device|network" "$log" | tail -8 || true
