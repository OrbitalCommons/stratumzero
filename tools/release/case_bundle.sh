#!/usr/bin/env bash
# Zip the case files that are checked in (nothing is rebuilt) for a release.
#   tools/release/case_bundle.sh v0.3.0 dist/stratumzero-case-v0.3.0.zip
set -euo pipefail
ver="${1:?usage: case_bundle.sh VERSION OUT.zip}"; out="${2:?usage: case_bundle.sh VERSION OUT.zip}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
case "$out" in /*) ;; *) out="$PWD/$out" ;; esac
top="stratumzero-case-$ver"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/$top/printed" "$tmp/$top/cnc" "$tmp/$top/oled-adapter"
c="$root/boards/stratumzero/case"
cp "$c"/export/*.3mf "$c"/stl/*.stl "$tmp/$top/printed/"
cp "$c/README.md" "$tmp/$top/printed/README.md"
cp "$c"/cnc/*.step "$c/cnc/README.md" "$tmp/$top/cnc/"
cp "$c"/oled-adapter/*.stl "$c"/oled-adapter/*.step "$c/oled-adapter/oled-adapter-plan.png" "$c/oled-adapter/README.md" "$tmp/$top/oled-adapter/"
cat > "$tmp/$top/README.txt" <<TXT
StratumZero case files, $ver

printed/        the 3D-printed case: three print-ready .3mf files (front shell, LED block,
                back plate) and the same parts as .stl in the model's own frame
cnc/            the machined aluminium version: STEP files and order notes
oled-adapter/   the spacer for the 25 x 27 mm display: print two

Each folder has a README with hardware, print settings and assembly.
Sources: https://github.com/OrbitalCommons/stratumzero/tree/$ver/boards/stratumzero/case
TXT
for need in printed/calibrator_case_front_shell.3mf printed/calibrator_case_ledblock.3mf printed/calibrator_case_backplate.3mf cnc/calibrator_case_cnc_shell.step cnc/calibrator_case_cnc_backplate.step oled-adapter/oled-adapter-bar-print.stl; do
  [ -s "$tmp/$top/$need" ] || { echo "case bundle: missing $need" >&2; exit 1; }
done
rm -f "$out"; (cd "$tmp" && zip -q -r -X "$out" "$top")
unzip -l "$out" | tail -n 1
