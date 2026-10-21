#!/usr/bin/env bash
# Run the full application on the host against the simulated board.
#   scripts/run_host_sim.sh [--http 8080] [--ntp 12300] [--warmup-s 10] [--trigger-ms 2300]
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$FW_DIR"
cargo run --release -p stratumzero-sim -- "$@"
