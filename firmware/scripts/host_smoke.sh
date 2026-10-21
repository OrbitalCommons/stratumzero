#!/usr/bin/env bash
# Automated smoke test against the host simulator (no emulator needed).
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$FW_DIR"
cargo build --release -p stratumzero-sim
./target/release/stratumzero-sim --http 18081 --ntp 12301 --warmup-s 5 >"$SZ_BUILD_DIR/host-sim.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
sleep 1
python3 scripts/smoke_test.py --base http://127.0.0.1:18081 --ntp 127.0.0.1:12301 --expect-sim "$@"
