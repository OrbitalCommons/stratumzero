#!/usr/bin/env bash
# One-time user-space tool install (no sudo): Xtensa Rust toolchain (espup),
# ldproxy, espflash, Espressif esp-emu, Espressif QEMU (reference only).
# ESP-IDF itself is downloaded by esp-idf-sys on the first device build
# into ~/.espressif (ESP_IDF_TOOLS_INSTALL_DIR=global).
set -euo pipefail
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
mkdir -p "$HOME/.local/bin"
arch=$(uname -m); case "$arch" in aarch64|arm64) triple=aarch64-unknown-linux-gnu; qarch=aarch64-linux-gnu;; x86_64) triple=x86_64-unknown-linux-gnu; qarch=x86_64-linux-gnu;; *) echo "unsupported $arch"; exit 1;; esac
if ! command -v espup >/dev/null; then
  curl -fsSL -o "$HOME/.local/bin/espup" "https://github.com/esp-rs/espup/releases/latest/download/espup-$triple" && chmod +x "$HOME/.local/bin/espup"
fi
[ -d "$HOME/.rustup/toolchains/esp" ] || espup install --targets esp32s2,esp32s3 --std
command -v ldproxy >/dev/null || cargo install ldproxy
command -v espflash >/dev/null || cargo install espflash
if ! command -v esp-emu >/dev/null; then
  curl -fsSL https://raw.githubusercontent.com/espressif/esp-emulator/main/install.sh | sh
fi
if [ ! -x "$HOME/.local/opt/esp-qemu/qemu/bin/qemu-system-xtensa" ]; then
  mkdir -p "$HOME/.local/opt/esp-qemu" && cd "$HOME/.local/opt/esp-qemu"
  tag=esp-develop-9.2.2-20260417; ver=esp_develop_9.2.2_20260417
  curl -fsSL -O "https://github.com/espressif/qemu/releases/download/$tag/qemu-xtensa-softmmu-$ver-$qarch.tar.xz"
  tar xf "qemu-xtensa-softmmu-$ver-$qarch.tar.xz"
fi
esp-emu --version; espflash --version; espup --version
"$HOME/.local/opt/esp-qemu/qemu/bin/qemu-system-xtensa" -machine help | grep -i esp || true
