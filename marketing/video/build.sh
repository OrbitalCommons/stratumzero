#!/bin/bash
# Build the launch film: music -> frames -> mp4. Needs uv, node (with Playwright), ffmpeg and
# the site checkout for three.js, the board models and the logo (SITE=...).
set -euo pipefail
cd "$(dirname "$0")"
SITE=${SITE:-$HOME/repos/orbitalcommons.github.io}
mkdir -p build/assets
cp "$SITE"/projects/stratumzero/vendor/*.js "$SITE"/projects/stratumzero/model/* "$SITE"/assets/mark.svg build/assets/
uv run -q --with trimesh --with numpy --with pillow --with resvg-py python prep_case_assets.py
uv run -q --with numpy --with scipy python music.py
[ "${SKIP_FRAMES:-}" ] || node capture.cjs frames "${WORKERS:-8}"
ffmpeg -hide_banner -loglevel error -y -framerate 30 -i build/frames/%05d.png -i build/music.wav -t 82 \
  -c:v libx264 -preset slow -crf 16 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -movflags +faststart \
  -af "loudnorm=I=-15:TP=-2:LRA=9,aresample=48000,alimiter=limit=0.71:attack=2:release=40:level=false,volume=-1.5dB,afade=t=out:st=80.2:d=1.8" -c:a aac -b:a 256k -ar 48000 build/stratumzero-launch.mp4
ffprobe -v error -show_entries format=duration,size -of csv=p=0 build/stratumzero-launch.mp4
