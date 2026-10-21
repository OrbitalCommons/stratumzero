# Source me: toolchain environment for the device/emulator builds.
# (espup writes ~/export-esp.sh with LIBCLANG_PATH for the Xtensa toolchain.)
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
[ -f "$HOME/export-esp.sh" ] && . "$HOME/export-esp.sh"
FW_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)"
export FW_DIR
export SZ_BUILD_DIR="$FW_DIR/build"
# emulator networking (host side of esp-emu's slirp port forwards)
export SZ_EMU_HTTP_PORT="${SZ_EMU_HTTP_PORT:-18080}"
export SZ_EMU_NTP_PORT="${SZ_EMU_NTP_PORT:-12300}"
mkdir -p "$SZ_BUILD_DIR"
