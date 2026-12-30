#!/usr/bin/env bash
# Build print-ready 1-page commercial & procurement PDFs from docs/commercial/.
#   tools/docs/build_commercial.sh [OUT_DIR]
# OUT_DIR defaults to build/docs. Needs pandoc (or uv) and Chrome/Chromium.
set -euo pipefail
cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
OUT_DIR=${1:-build/docs}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$OUT_DIR"

PANDOC=(pandoc)
if ! command -v pandoc >/dev/null; then
  PANDOC=("$(uv run -q --with pypandoc_binary python -c 'import pypandoc; print(pypandoc.get_pandoc_path())')")
fi
CHROME=${CHROME:-$(command -v google-chrome || command -v chromium || command -v chromium-browser || true)}
[ -n "$CHROME" ] || CHROME=$(ls -d "$HOME"/Library/Caches/ms-playwright/chromium-*/chrome-mac*/*.app/Contents/MacOS/* "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" 2>/dev/null | head -1)
[ -x "$CHROME" ] || { echo "no Chrome/Chromium found; set CHROME=/path/to/chrome" >&2; exit 1; }

build_one() {
  local src=$1 out_name=$2 title=$3
  local html="$W/${out_name%.pdf}.html"
  local pdf="$PWD/$OUT_DIR/$out_name"
  "${PANDOC[@]}" "$src" -f gfm -t html5 --standalone --embed-resources \
    --metadata pagetitle="$title" --css tools/docs/commercial.css -o "$html"
  "$CHROME" --headless=new --disable-gpu --no-sandbox --no-pdf-header-footer \
    --print-to-pdf="$pdf" "file://$html" 2>/dev/null
  [ -s "$pdf" ] || { echo "PDF was not written: $pdf" >&2; exit 1; }
  echo "$OUT_DIR/$out_name ($(wc -c < "$pdf" | tr -d ' ') bytes)"
}

build_one docs/commercial/datasheet.md StratumZero-datasheet.pdf "StratumZero Datasheet"
build_one docs/commercial/sole-source-justification.md StratumZero-sole-source-justification.pdf "StratumZero Sole-Source Justification"
build_one docs/commercial/calibration-certificate-template.md StratumZero-calibration-certificate-sample.pdf "StratumZero Sample Calibration Certificate"
