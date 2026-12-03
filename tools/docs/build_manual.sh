#!/usr/bin/env bash
# Build docs/manual.md into a versioned PDF.
#   tools/docs/build_manual.sh [VERSION] [OUT.pdf]
# VERSION defaults to `git describe`; OUT to build/docs/StratumZero-manual-<VERSION>.pdf.
# Needs pandoc (or uv, which fetches one) and Chrome/Chromium (CHROME=/path overrides).
set -euo pipefail
cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
VERSION=${1:-$(git describe --tags --always --dirty)}
OUT=${2:-build/docs/StratumZero-manual-$VERSION.pdf}
SHA=$(git rev-parse --short HEAD)
DATE=$(git log -1 --format=%cs)
REPO=${GITHUB_REPOSITORY:-OrbitalCommons/stratumzero}
REF=${MANUAL_LINK_REF:-$(git rev-parse HEAD)}
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$(dirname "$OUT")"

PANDOC=(pandoc)
if ! command -v pandoc >/dev/null; then   # no system pandoc: borrow the one in the pypandoc_binary wheel
  PANDOC=("$(uv run -q --with pypandoc_binary python -c 'import pypandoc; print(pypandoc.get_pandoc_path())')")
fi
CHROME=${CHROME:-$(command -v google-chrome || command -v chromium || command -v chromium-browser || true)}
[ -n "$CHROME" ] || CHROME=$(ls -d "$HOME"/Library/Caches/ms-playwright/chromium-*/chrome-mac*/*.app/Contents/MacOS/* "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" 2>/dev/null | head -1)
[ -x "$CHROME" ] || { echo "no Chrome/Chromium found; set CHROME=/path/to/chrome" >&2; exit 1; }

# links out of docs/ become links to the repository at this commit
sed -E "s#\]\(\.\./([^)]*)\)#](https://github.com/$REPO/blob/$REF/\1)#g" docs/manual.md > "$W/manual.md"
cat > "$W/cover.html" <<H
<div class="cover"><h1>StratumZero</h1><div class="sub">User manual</div>
<dl><dt>Version</dt><dd>$VERSION</dd><dt>Date</dt><dd>$DATE</dd><dt>Source</dt><dd>$REPO @ $SHA</dd><dt>Hardware</dt><dd>revision A carrier, Affogato module v1</dd></dl></div>
H
cat > "$W/footer.css" <<H
@page { @bottom-left { content: "StratumZero user manual · $VERSION"; font: 8pt sans-serif; color: #6a7283; }
        @bottom-right { content: counter(page) " / " counter(pages); font: 8pt sans-serif; color: #6a7283; } }
@page :first { @bottom-left { content: none; } @bottom-right { content: none; } }
H
"${PANDOC[@]}" "$W/manual.md" -f gfm -t html5 --standalone --embed-resources --resource-path=docs \
  --metadata pagetitle="StratumZero user manual $VERSION" --css tools/docs/manual.css --css "$W/footer.css" \
  --include-before-body "$W/cover.html" -o "$W/manual.html"
"$CHROME" --headless=new --disable-gpu --no-sandbox --no-pdf-header-footer --print-to-pdf="$PWD/$OUT" "file://$W/manual.html" 2>/dev/null
[ -s "$OUT" ] || { echo "PDF was not written" >&2; exit 1; }
echo "$OUT ($(wc -c < "$OUT" | tr -d ' ') bytes)"
