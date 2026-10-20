#!/usr/bin/env bash
# Host unit + integration tests (core logic against the simulated board).
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$FW_DIR"
cargo test --workspace "$@"
