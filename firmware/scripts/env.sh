# Source me: toolchain environment for the device/emulator builds.
# (espup writes ~/export-esp.sh with LIBCLANG_PATH for the Xtensa toolchain.)
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
[ -f "$HOME/export-esp.sh" ] && . "$HOME/export-esp.sh"
FW_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)"
export FW_DIR
export GCAL_BUILD_DIR="$FW_DIR/build"
# emulator networking (host side of esp-emu's slirp port forwards)
export GCAL_EMU_HTTP_PORT="${GCAL_EMU_HTTP_PORT:-18080}"
export GCAL_EMU_NTP_PORT="${GCAL_EMU_NTP_PORT:-12300}"
mkdir -p "$GCAL_BUILD_DIR"
