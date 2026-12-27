#!/usr/bin/env bash
# Builds the desktop program for macOS and Linux with FFmpeg linked in: target/release/camgrove-desktop.
# It is the one of the releases. To use the FFmpeg of the system instead: cargo build -p camgrove-desktop
#
# FFmpeg comes from vcpkg (vcpkg.json), which is brought here the first time. In Linux it needs:
#   libva-dev libdrm-dev libasound2-dev libclang-dev nasm pkg-config autoconf automake libtool
#
#   scripts/build-desktop.sh            # other arguments go to cargo, as in: clippy, test, --locked
set -euo pipefail
cd "$(dirname "$0")/.."

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) triplet=arm64-osx; export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
  Darwin-x86_64) triplet=x64-osx; export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
  Linux-x86_64) triplet=x64-linux ;;
  *) echo "no recipe for this computer" >&2; exit 1 ;;
esac

# Not in target: what keeps it between the runs of CI only keeps what is of cargo.
tool=.vcpkg/tool
baseline="$(sed -nE 's/.*"builtin-baseline": "([0-9a-f]+)".*/\1/p' vcpkg.json)"
if [ "$(git -C "$tool" rev-parse HEAD 2>/dev/null)" != "$baseline" ] || [ ! -x "$tool/vcpkg" ]; then
  mkdir -p "$tool"
  git init -q "$tool"
  git -C "$tool" fetch -q --depth=1 https://github.com/microsoft/vcpkg "$baseline"
  git -C "$tool" checkout -q FETCH_HEAD
  "$tool/bootstrap-vcpkg.sh" -disableMetrics
fi
VCPKG_ROOT="$PWD/$tool" "$tool/vcpkg" install --overlay-ports=scripts/vcpkg --triplet "$triplet" --x-manifest-root="$PWD" --x-install-root="$PWD/.vcpkg/installed"
export FFMPEG_DIR="$PWD/.vcpkg/installed/$triplet"

what="${1:-}"
case "$what" in
  clippy) cargo clippy -p camgrove-desktop --all-targets "${@:2}" -- -D warnings ;;
  test) cargo test -p camgrove-desktop "${@:2}" ;;
  *) cargo build -p camgrove-desktop --release "$@" ;;
esac
